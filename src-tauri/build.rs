fn main() {
    #[cfg(feature = "desktop")]
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "shell_ready",
            "check_git_installation",
            "open_repository",
            "close_repository",
            "get_repository_status",
            "start_repository_probe",
            "get_task",
            "cancel_task",
        ]),
    ))
    .expect("failed to validate desktop permissions");
}
