//! The generate-* commands must never replace an existing key: a lost master
//! signing key cannot be recovered.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use tempfile::tempdir;

fn ghostkey(args: &[&str], output_dir: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ghostkey"))
        .args(args)
        .arg("--output-dir")
        .arg(output_dir)
        .output()
        .unwrap()
}

fn assert_ok(out: &Output) {
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
}

fn assert_refused(out: &Output) {
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "should refuse: {stderr}");
    assert!(stderr.contains("already exists"), "{stderr}");
}

/// `files` are the two files the command writes.
fn check_command(args: &[&str], files: [&str; 2]) {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("out");
    let read = || files.map(|f| fs::read(dir.join(f)).unwrap());

    assert_ok(&ghostkey(args, &dir));
    let first = read();
    assert_refused(&ghostkey(args, &dir));
    assert_eq!(read(), first, "a refused run changed a file");

    // Either file alone is enough to refuse, and nothing is written beside it.
    for (kept, removed) in [(0, 1), (1, 0)] {
        let removed_file = dir.join(files[removed]);
        fs::remove_file(&removed_file).unwrap();
        assert_refused(&ghostkey(args, &dir));
        assert_eq!(fs::read(dir.join(files[kept])).unwrap(), first[kept]);
        assert!(!removed_file.exists());
        fs::write(&removed_file, &first[removed]).unwrap();
    }

    // So is a dangling symlink, say to a key volume that is not mounted.
    #[cfg(unix)]
    for (linked, other) in [(0, 1), (1, 0)] {
        let dir = tempdir().unwrap();
        let target = dir.path().join("unmounted.pem");
        std::os::unix::fs::symlink(&target, dir.path().join(files[linked])).unwrap();
        assert_refused(&ghostkey(args, dir.path()));
        assert!(!target.exists());
        assert!(!dir.path().join(files[other]).exists());
    }
}

#[test]
fn generate_commands_do_not_replace_existing_files() {
    let tmp = tempdir().unwrap();
    let keys = tmp.path().to_str().unwrap();
    let master_key = tmp.path().join("master_signing_key.pem");
    let master = ["generate-master-key"];
    let notary = [
        "generate-notary",
        "--info",
        "test",
        "--master-signing-key",
        master_key.to_str().unwrap(),
    ];
    let ghost = ["generate-ghost-key", "--notary-dir", keys];
    assert_ok(&ghostkey(&master, tmp.path()));
    assert_ok(&ghostkey(&notary, tmp.path()));

    check_command(
        &master,
        ["master_signing_key.pem", "master_verifying_key.pem"],
    );
    check_command(
        &notary,
        ["notary_signing_key.pem", "notary_certificate.pem"],
    );
    check_command(
        &ghost,
        ["ghost_key_signing_key.pem", "ghost_key_certificate.pem"],
    );
}
