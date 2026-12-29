use std::process::Command;

/// The user must be told when a private key file is left with its folder's
/// access rules, which happens on every system but Unix.
#[test]
fn warns_when_key_file_access_is_not_restricted() {
    let dir = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_ghostkey"))
        .args(["generate-master-key", "--output-dir"])
        .arg(dir.path())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert_eq!(
        stderr.contains("was not restricted"),
        cfg!(not(unix)),
        "{stderr}"
    );
}
