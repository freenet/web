//! `ghostkey sign-message` must never leave the user unsure whether it signed a file's contents or
//! the text on the command line. A mistyped path once produced a valid signature over the path.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::TempDir;

/// Runs the CLI in `dir`, so tests can use relative paths as a user would.
fn ghostkey(dir: &Path, args: &[impl AsRef<OsStr>]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ghostkey"))
        .current_dir(dir)
        .args(args)
        .output()
        .expect("run ghostkey")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn ok(output: Output) -> String {
    assert!(
        output.status.success(),
        "unexpected failure: {}",
        text(&output.stderr)
    );
    text(&output.stdout)
}

/// A directory holding a ghost key and `message.txt`.
struct Fixture(TempDir);

impl Fixture {
    const CONTENTS: &'static [u8] = b"contents of the file\n\xff\x00";

    fn new() -> Self {
        let fixture = Self(TempDir::new().unwrap());
        let dir = fixture.0.path();
        ok(ghostkey(
            dir,
            &["generate-master-key", "--output-dir", "master"],
        ));
        ok(ghostkey(
            dir,
            &[
                "generate-notary",
                "--master-signing-key",
                "master/master_signing_key.pem",
                "--info",
                "test",
                "--output-dir",
                "notary",
            ],
        ));
        ok(ghostkey(
            dir,
            &[
                "generate-ghost-key",
                "--notary-dir",
                "notary",
                "--output-dir",
                "ghost",
            ],
        ));
        fs::write(dir.join("message.txt"), Self::CONTENTS).unwrap();
        fixture
    }

    fn sign(&self, message_args: &[impl AsRef<OsStr>]) -> Output {
        let mut args: Vec<&OsStr> = [
            "sign-message",
            "--ghost-certificate",
            "ghost/ghost_key_certificate.pem",
            "--ghost-signing-key",
            "ghost/ghost_key_signing_key.pem",
            "--output",
            "signed.pem",
        ]
        .map(OsStr::new)
        .to_vec();
        args.extend(message_args.iter().map(AsRef::as_ref));
        ghostkey(self.0.path(), &args)
    }

    fn signed_file(&self) -> PathBuf {
        self.0.path().join("signed.pem")
    }

    /// The message inside `signed.pem`, after checking its signature.
    fn signed_message(&self) -> Vec<u8> {
        ok(ghostkey(
            self.0.path(),
            &[
                "verify-signed-message",
                "--signed-message",
                "signed.pem",
                "--master-verifying-key",
                "master/master_verifying_key.pem",
                "--output",
                "verified",
            ],
        ));
        fs::read(self.0.path().join("verified")).unwrap()
    }
}

#[test]
fn message_file_signs_the_contents() {
    let fixture = Fixture::new();
    let stdout = ok(fixture.sign(&["--message-file", "./message.txt"]));
    assert!(
        stdout.contains("Signing the contents of ./message.txt (23 bytes)"),
        "{stdout}"
    );
    assert_eq!(fixture.signed_message(), Fixture::CONTENTS);
}

/// Linux only: macOS does not allow such a file name.
#[cfg(target_os = "linux")]
#[test]
fn message_file_name_need_not_be_utf8() {
    use std::os::unix::ffi::OsStrExt;

    let fixture = Fixture::new();
    let name = OsStr::from_bytes(b"ok\xff");
    fs::write(fixture.0.path().join(name), "odd name").unwrap();
    ok(fixture.sign(&[OsStr::new("--message-file"), name]));
    assert_eq!(fixture.signed_message(), b"odd name");
}

#[test]
fn message_file_that_cannot_be_read_is_an_error() {
    let fixture = Fixture::new();
    // Mistyped, and a directory.
    for path in ["./mesage.txt", "ghost"] {
        let output = fixture.sign(&["--message-file", path]);
        let stderr = text(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{path}: {stderr}");
        assert!(
            stderr.contains(&format!("to read message file {path}:")),
            "{stderr}"
        );
        assert!(!fixture.signed_file().exists(), "{path} was signed");
    }
}

#[test]
fn message_says_when_it_signed_the_text_itself() {
    let fixture = Fixture::new();
    let stdout = ok(fixture.sign(&["--message", "./mesage.txt"]));
    assert!(
        stdout.contains("Signing the --message text itself (12 bytes), not a file"),
        "{stdout}"
    );
    assert!(stdout.contains("--message-file"), "{stdout}");
    assert_eq!(fixture.signed_message(), b"./mesage.txt");
}

#[test]
fn message_naming_a_file_still_signs_its_contents_and_says_so() {
    let fixture = Fixture::new();
    let stdout = ok(fixture.sign(&["--message", "./message.txt"]));
    assert!(
        stdout.contains("Signing the contents of ./message.txt (23 bytes)"),
        "{stdout}"
    );
    assert_eq!(fixture.signed_message(), Fixture::CONTENTS);
}

#[test]
fn exactly_one_message_option_is_required() {
    let fixture = Fixture::new();
    for args in [
        &[][..],
        &["--message", "hello", "--message-file", "./message.txt"][..],
    ] {
        let output = fixture.sign(args);
        let stderr = text(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {stderr}");
        assert!(stderr.contains("--message-file <FILE>"), "{stderr}");
        assert!(!fixture.signed_file().exists(), "{args:?} was signed");
    }
}
