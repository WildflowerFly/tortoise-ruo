#[test]
fn checked_in_types_are_generated_from_rust() {
    assert_eq!(
        git_jun::domain::dto::typescript_contract(),
        include_str!("../../src/lib/ipc/dto.ts").replace("\r\n", "\n"),
        "Regenerate with cargo run --manifest-path src-tauri/Cargo.toml --no-default-features --example export_ipc > src/lib/ipc/dto.ts"
    );
}
