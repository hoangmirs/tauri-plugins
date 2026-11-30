const COMMANDS: &[&str] = &[
    "get",
    "set",
    "remove",
    "mark",
    "device_check_token",
    "device_check",
    "install_referrer",
];

fn main() {
    tauri_plugin::Builder::new(COMMANDS)
        .ios_path("ios")
        .android_path("android")
        .build();
}
