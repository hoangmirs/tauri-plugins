const COMMANDS: &[&str] = &["start", "status", "connect", "read", "write"];

fn main() {
    tauri_plugin::Builder::new(COMMANDS)
        .android_path("android")
        .build();
}
