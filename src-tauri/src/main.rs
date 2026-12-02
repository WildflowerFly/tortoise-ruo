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
    use git_jun::commands;
    tauri::Builder::default()
        .setup(|app| {
            commands::setup(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            shell_ready,
            commands::check_git_installation,
            commands::open_repository,
            commands::close_repository,
            commands::get_repository_status,
            commands::start_repository_probe,
            commands::get_task,
            commands::cancel_task,
        ])
        .run(tauri::generate_context!())
        .expect("failed to start GitJun");
}

#[cfg(not(feature = "desktop"))]
fn main() {}
