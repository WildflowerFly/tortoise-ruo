fn main() {
    #[cfg(feature = "desktop")]
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "shell_ready",
            "check_git_installation",
            "open_repository",
            "create_repository",
            "pick_repository_directory",
            "get_settings",
            "update_settings",
            "get_recent_repositories",
            "remove_recent_repository",
            "close_repository",
            "get_repository_status",
            "get_local_status",
            "get_diff",
            "compare_branches",
            "preview_branch_merge",
            "get_comparison_refs",
            "change_local_hunks",
            "commit_changes",
            "amend_commit",
            "get_remotes",
            "preview_remote_removal",
            "edit_remote",
            "get_remote_branches",
            "set_remote_upstream",
            "change_local_files",
            "open_local_file",
            "start_repository_probe",
            "get_task",
            "cancel_task",
        ]),
    ))
    .expect("failed to validate desktop permissions");
}
