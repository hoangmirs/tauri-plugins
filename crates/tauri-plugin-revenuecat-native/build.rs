const COMMANDS: &[&str] = &["call", "listen", "unlisten"];

fn main() {
    tauri_plugin::Builder::new(COMMANDS)
        .android_path("android")
        .ios_path("ios")
        .build();
    // The target's, not this build script's: a universal Mac build runs this
    // once for each architecture, both on one host.
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("macos") => mac::build(),
        Ok("ios") => ios::copy_bundles(),
        _ => {}
    }
}

/// The resource bundles of `RevenueCat`'s Swift packages, copied into the app
/// that Xcode is building.
///
/// Only the static library reaches the app through Cargo. Without the bundles,
/// a paywall stops the app with a `fatalError`.
mod ios {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::SystemTime;

    const BUNDLES: [&str; 2] = [
        "RevenueCat_RevenueCat.bundle",
        "RevenueCat_RevenueCatUI.bundle",
    ];

    pub fn copy_bundles() {
        let vars = ["TARGET_BUILD_DIR", "UNLOCALIZED_RESOURCES_FOLDER_PATH"];
        for var in vars {
            println!("cargo:rerun-if-env-changed={var}");
        }
        let [Some(built), Some(resources)] = vars.map(std::env::var_os) else {
            // Not Xcode's build, such as `cargo check`. There is no app.
            return;
        };
        let app = PathBuf::from(built).join(resources);
        let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
        for name in BUNDLES {
            let from = find(&out.join("swift-rs"), name, 8)
                .unwrap_or_else(|| panic!("Swift Package Manager built no {name}"));
            let to = app.join(name);
            // Cargo runs this script again when the file is gone, which is how
            // a clean in Xcode gets the bundle back.
            println!("cargo:rerun-if-changed={}", to.join("Info.plist").display());
            copy(&from, &to)
                .unwrap_or_else(|e| panic!("cannot copy {name} to {}: {e}", app.display()));
        }
    }

    fn find(root: &Path, name: &str, depth: usize) -> Option<PathBuf> {
        let mut dirs: Vec<PathBuf> = fs::read_dir(root)
            .ok()?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_dir() && !path.is_symlink())
            .collect();
        dirs.sort();
        if let Some(hit) = dirs
            .iter()
            .find(|d| d.file_name().is_some_and(|f| f == name))
        {
            return Some(hit.clone());
        }
        let depth = depth.checked_sub(1)?;
        dirs.iter().find_map(|d| find(d, name, depth))
    }

    fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let target = to.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                copy(&entry.path(), &target)?;
            } else {
                fs::write(&target, fs::read(entry.path())?)?;
                // Cargo compares this with the time the script started. A file
                // dated now would run the script again on every build.
                fs::File::open(&target)?.set_modified(SystemTime::UNIX_EPOCH)?;
            }
        }
        Ok(())
    }
}

/// The Mac's Swift, built into a static library with Swift Package Manager.
///
/// This does not go through `swift-rs`: on a macOS target `swift-rs` builds for
/// the host's architecture, so the other half of a universal app would not
/// link.
mod mac {
    use std::env;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    /// Each file, and where the package in `OUT_DIR` has it. Built there, not
    /// here: a build script must not write into its crate, and Swift Package
    /// Manager writes beside the manifest.
    const FILES: [(&str, &str); 4] = [
        ("macos/Package.swift", "Package.swift"),
        ("macos/Package.resolved", "Package.resolved"),
        ("macos/Bridge.swift", "Sources/Bridge.swift"),
        ("ios/Sources/Calls.swift", "Sources/Calls.swift"),
    ];
    const LIB: &str = "RevenueCatNativeMac";
    const LOWEST: (u32, u32) = (12, 0);

    pub fn build() {
        println!("cargo:rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET");
        let out = PathBuf::from(env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
        let package = out.join("mac");
        fs::create_dir_all(package.join("Sources")).expect("the package folder exists");
        for (from, to) in FILES {
            println!("cargo:rerun-if-changed={from}");
            let source = fs::read(from).unwrap_or_else(|e| panic!("cannot read {from}: {e}"));
            fs::write(package.join(to), source).expect("the package's file copies");
        }

        let arch = env::var("CARGO_CFG_TARGET_ARCH").expect("cargo sets CARGO_CFG_TARGET_ARCH");
        let arch = if arch == "aarch64" { "arm64" } else { &arch };
        let triple = format!("{arch}-apple-macosx{}", deployment_target());
        // The SDK stops a release build that has a Test Store key, so a debug app
        // needs a debug SDK.
        let config = match env::var("PROFILE").as_deref() {
            Ok("debug") => "debug",
            _ => "release",
        };
        let swift = || {
            let mut command = Command::new("xcrun");
            command
                .args(["--sdk", "macosx", "swift", "build", "-c", config])
                .args(["--triple", &triple, "--product", LIB, "--package-path"])
                .arg(&package);
            command
        };
        let status = swift()
            .status()
            .expect("swift runs. Install Xcode or its command line tools");
        assert!(
            status.success(),
            "swift build failed on the Mac's RevenueCat code. The first build downloads RevenueCat's packages, so it needs a network"
        );
        let bin = stdout(swift().arg("--show-bin-path"));

        println!("cargo:rustc-link-search=native={bin}");
        println!("cargo:rustc-link-lib=static={LIB}");
        println!("cargo:rustc-link-lib=framework=StoreKit");
        // The Swift runtime: the system's own, as the SDK describes it, and the
        // toolchain's static compatibility shims.
        let sdk = stdout(Command::new("xcrun").args(["--sdk", "macosx", "--show-sdk-path"]));
        println!("cargo:rustc-link-search=native={sdk}/usr/lib/swift");
        let swiftc = stdout(Command::new("xcrun").args(["--sdk", "macosx", "--find", "swiftc"]));
        copy_shims(Path::new(&swiftc), &out);
        println!("cargo:rustc-link-search=native={}", out.display());
        // Clang's own runtime: SwiftUI code in the SDK asks it for the system's
        // version, and rustc links without it.
        let clang = stdout(Command::new("xcrun").args(["clang", "--print-resource-dir"]));
        println!("cargo:rustc-link-search=native={clang}/lib/darwin");
        println!("cargo:rustc-link-lib=dylib=clang_rt.osx");
        // For this crate's own tests, which target a macOS older than 12.
        println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    }

    /// Only the shims, copied beside the library. Their folder also holds
    /// back-deployed runtime dylibs named `@rpath/...`. A search of that folder
    /// links the app to those instead of the system's, and the app then fails
    /// to start.
    fn copy_shims(swiftc: &Path, out: &Path) {
        let Some(toolchain) = swiftc.parent().and_then(Path::parent) else {
            return;
        };
        let Ok(entries) = fs::read_dir(toolchain.join("lib/swift/macosx")) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("libswiftCompatibility") && name.ends_with(".a") {
                fs::copy(entry.path(), out.join(&*name)).expect("the shim copies");
            }
        }
    }

    /// The app's own lowest macOS, never below 12. The Tauri CLI sets
    /// `MACOSX_DEPLOYMENT_TARGET` from `minimumSystemVersion`.
    fn deployment_target() -> String {
        let parse = |v: &str| -> Option<(u32, u32)> {
            let mut parts = v.trim().split('.');
            let major = parts.next()?.parse().ok()?;
            let minor = parts.next().map_or(Some(0), |m| m.parse().ok())?;
            Some((major, minor))
        };
        let asked = env::var("MACOSX_DEPLOYMENT_TARGET")
            .ok()
            .and_then(|v| parse(&v));
        let (major, minor) = match asked {
            Some(v) if v >= LOWEST => v,
            Some(v) => {
                println!(
                    "cargo:warning=tauri-plugin-revenuecat-native needs macOS {}.{}, and the app targets {}.{}: the app may not open on the older Macs",
                    LOWEST.0, LOWEST.1, v.0, v.1
                );
                LOWEST
            }
            None => LOWEST,
        };
        format!("{major}.{minor}")
    }

    fn stdout(command: &mut Command) -> String {
        let out = command
            .output()
            .expect("xcrun runs. Install Xcode or its command line tools");
        assert!(
            out.status.success(),
            "{command:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout)
            .expect("xcrun prints UTF-8")
            .trim()
            .to_owned()
    }
}
