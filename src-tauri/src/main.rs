#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(feature = "desktop")]
#[tauri::command]
fn shell_ready() -> Result<(), String> {
    if let Some(path) = std::env::var_os("GITJUN_SMOKE_MARKER") {
        std::fs::write(path, "ready").map_err(|_| "无法写入桌面启动记录".to_owned())?;
    }
    Ok(())
}

#[cfg(feature = "desktop")]
fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![shell_ready])
        .run(tauri::generate_context!())
        .expect("failed to start GitJun");
}

#[cfg(not(feature = "desktop"))]
fn main() {}
