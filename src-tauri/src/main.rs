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
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .setup(|app| commands::setup(app.handle()))
        .invoke_handler(tauri::generate_handler![
            shell_ready,
            commands::check_git_installation,
            commands::open_repository,
            commands::create_repository,
            commands::pick_repository_directory,
            commands::get_settings,
            commands::update_settings,
            commands::get_recent_repositories,
            commands::remove_recent_repository,
            commands::close_repository,
            commands::get_repository_status,
            commands::get_local_status,
            commands::get_diff,
            commands::get_commit_history,
            commands::get_commit_detail,
            commands::compare_commits,
            commands::get_local_branches,
            commands::edit_local_branch,
            commands::checkout_commit,
            commands::revert_commit,
            commands::compare_branches,
            commands::preview_branch_merge,
            commands::execute_branch_merge,
            commands::get_comparison_refs,
            commands::change_local_hunks,
            commands::commit_changes,
            commands::amend_commit,
            commands::get_remotes,
            commands::preview_remote_removal,
            commands::edit_remote,
            commands::start_remote_fetch,
            commands::query_remote_branches,
            commands::get_remote_branches,
            commands::set_remote_upstream,
            commands::change_local_files,
            commands::open_local_file,
            commands::start_repository_probe,
            commands::get_task,
            commands::cancel_task,
        ])
        .run(tauri::generate_context!())
        .expect("failed to start GitJun");
}

#[cfg(not(feature = "desktop"))]
fn main() {}
