//! A file name need not be valid UTF-8 on Unix, so `ghostkey` must not panic (exit code 101) when
//! an argument is not.
#![cfg(unix)]

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::process::{Command, Output};

fn ghostkey(args: &[&[u8]]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ghostkey"))
        .args(args.iter().map(|arg| OsStr::from_bytes(arg)))
        .output()
        .expect("run ghostkey")
}

#[test]
fn an_option_that_needs_utf8_is_a_usage_error() {
    let output = ghostkey(&[b"generate-master-key", b"--output-dir", b"no\xff/dir"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("invalid UTF-8"), "{stderr}");
}

#[test]
fn legacy_names_are_still_warned_about() {
    let output = ghostkey(&[b"verify-delegate", b"--delegate-certificate=no\xff.pem"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert!(
        stderr.contains("subcommand 'verify-delegate' is deprecated"),
        "{stderr}"
    );
    assert!(
        stderr.contains("flag '--delegate-certificate' is deprecated"),
        "{stderr}"
    );
}
