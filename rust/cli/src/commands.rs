use colored::Colorize;
use ed25519_dalek::*;
use ghostkey_lib::armorable::*;
use ghostkey_lib::blind_rsa::SecretKey as RSASigningKey;
use ghostkey_lib::errors::GhostkeyError;
use ghostkey_lib::ghost_key_certificate::GhostkeyCertificateV1;
use ghostkey_lib::notary_certificate::NotaryCertificateV1;
use ghostkey_lib::signed_message::SignedMessage;
use ghostkey_lib::util::create_keypair;
use log::info;
use rand_core::OsRng;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

/// Canonical on-disk filenames for the notary certificate and signing key.
pub const NOTARY_CERT_FILENAME: &str = "notary_certificate.pem";
pub const NOTARY_SIGNING_KEY_FILENAME: &str = "notary_signing_key.pem";

/// Legacy (pre-0.2.0) on-disk filenames, still accepted for reads.
pub const LEGACY_DELEGATE_CERT_FILENAME: &str = "delegate_certificate.pem";
pub const LEGACY_DELEGATE_SIGNING_KEY_FILENAME: &str = "delegate_signing_key.pem";

/// Resolve a notary file from a directory, accepting the legacy filename as a
/// fallback with a deprecation warning. Returns the path that exists.
///
/// Note that this resolves cert and signing-key files independently. In the
/// CLI that's fine because `generate-notary` always writes both with the
/// same scheme in the same call, so partial migrations aren't created by
/// this code path. The API server (which DOES face partial-migration risk
/// across per-amount files) uses a different directory-level resolver in
/// `rust/api/src/delegates.rs::pick_scheme`.
pub fn resolve_notary_file(dir: &Path, canonical: &str, legacy: &str) -> PathBuf {
    let new_path = dir.join(canonical);
    if new_path.exists() {
        return new_path;
    }
    let old_path = dir.join(legacy);
    if old_path.exists() {
        eprintln!(
            "{}: reading legacy file {}. Rename to {} — the old name will \
             be removed in a future release. See freenet/web#24.",
            "warning".yellow(),
            old_path.display(),
            canonical,
        );
        return old_path;
    }
    // Return the canonical path so the caller sees a clean "not found" error.
    new_path
}

/// Fail if any of a generate command's output files already exists: replacing a
/// signing key would lose it for good.
///
/// Checked before anything is written, so a refusal never leaves a new file
/// next to an old one. A dangling symlink counts as existing: it may point at a
/// key volume that is not mounted.
fn refuse_existing(files: &[&Path]) -> Result<(), GhostkeyError> {
    for file in files {
        match fs::symlink_metadata(file) {
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {}", file.display(), e).into()),
            Ok(_) => {
                return Err(format!(
                    "{} already exists, and ghostkey never replaces a key. Choose another \
                     --output-dir, or move the existing files elsewhere first.",
                    file.display()
                )
                .into())
            }
        }
    }
    Ok(())
}

/// Write a key or certificate to a new file, failing if it exists (even if it
/// appeared after `refuse_existing` looked). On Unix a `private` file is
/// readable only by its owner from the start.
#[cfg_attr(not(unix), allow(unused_variables))]
fn write_new_file<T: Armorable>(
    value: &T,
    file: &Path,
    private: bool,
) -> Result<(), GhostkeyError> {
    let armored = value.to_armored_string()?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(file)
        .and_then(|mut f| f.write_all(armored.as_bytes()))
        .map_err(|e| format!("{}: {} (the new key pair is incomplete)", file.display(), e).into())
}

pub fn generate_master_key_cmd(output_dir: &Path, ignore_permissions: bool) -> i32 {
    let (signing_key, verifying_key) = match create_keypair(&mut OsRng) {
        Ok(keypair) => keypair,
        Err(e) => {
            eprintln!("{} to create keypair: {}", "Failed".red(), e);
            return 1;
        }
    };
    let signing_key: SigningKey = signing_key.into();
    let verifying_key: VerifyingKey = verifying_key.into();
    let signing_key_file = output_dir.join("master_signing_key.pem");
    let verifying_key_file = output_dir.join("master_verifying_key.pem");
    if let Err(e) = refuse_existing(&[&signing_key_file, &verifying_key_file]) {
        eprintln!("{} to generate master key: {}", "Failed".red(), e);
        return 1;
    }
    info!(
        "Writing master signing key to {}",
        signing_key_file.display()
    );
    if let Err(e) = write_new_file(&signing_key, &signing_key_file, true) {
        eprintln!("{} to write master signing key: {}", "Failed".red(), e);
        return 1;
    }
    if let Err(e) = restrict_to_owner(&signing_key_file) {
        eprintln!(
            "{} to set permissions on master signing key file: {}",
            "Failed".red(),
            e
        );
        return 1;
    }
    println!(
        "{} written {}: {}",
        "Master signing key",
        "successfully".green(),
        signing_key_file.display().to_string().yellow()
    );
    info!(
        "Writing master verifying key to {}",
        verifying_key_file.display()
    );
    if let Err(e) = write_new_file(&verifying_key, &verifying_key_file, false) {
        eprintln!("{} to write master verifying key: {}", "Failed".red(), e);
        return 1;
    }
    println!(
        "{} written {}: {}",
        "Master verifying key",
        "successfully".green(),
        verifying_key_file.display().to_string().yellow()
    );
    if !ignore_permissions {
        if let Err(e) = require_strict_permissions(&signing_key_file) {
            eprintln!(
                "{} to set permissions on master signing key file: {}",
                "Failed".red(),
                e
            );
            return 1;
        }
    } else {
        info!(
            "Ignoring permission checks for {}",
            signing_key_file.display()
        );
    }
    0
}

pub fn generate_notary_cmd(
    master_signing_key: &SigningKey,
    info: &String,
    output_dir: &Path,
    ignore_permissions: bool,
) -> i32 {
    let (notary_certificate, notary_signing_key) =
        match NotaryCertificateV1::new(&master_signing_key, &info) {
            Ok(result) => result,
            Err(e) => {
                eprintln!("{} to create notary certificate: {}", "Failed".red(), e);
                return 1;
            }
        };
    let notary_certificate_file = output_dir.join(NOTARY_CERT_FILENAME);
    let notary_signing_key_file = output_dir.join(NOTARY_SIGNING_KEY_FILENAME);
    if let Err(e) = refuse_existing(&[&notary_signing_key_file, &notary_certificate_file]) {
        eprintln!("{} to generate notary key: {}", "Failed".red(), e);
        return 1;
    }
    info!(
        "Writing notary certificate to {}",
        notary_certificate_file.display()
    );
    if let Err(e) = write_new_file(&notary_certificate, &notary_certificate_file, false) {
        eprintln!("{} to write notary certificate: {}", "Failed".red(), e);
        return 1;
    }
    println!(
        "{} written {}: {}",
        "Notary certificate",
        "successfully".green(),
        notary_certificate_file.display().to_string().yellow()
    );
    info!(
        "Writing notary signing key to {}",
        notary_signing_key_file.display()
    );
    if let Err(e) = write_new_file(&notary_signing_key, &notary_signing_key_file, true) {
        eprintln!("{} to write notary signing key: {}", "Failed".red(), e);
        return 1;
    }
    if let Err(e) = restrict_to_owner(&notary_signing_key_file) {
        eprintln!(
            "{} to set permissions on notary signing key file: {}",
            "Failed".red(),
            e
        );
        return 1;
    }
    println!(
        "{} written {}: {}",
        "Notary signing key",
        "successfully".green(),
        notary_signing_key_file.display().to_string().yellow()
    );
    if !ignore_permissions {
        if let Err(e) = require_strict_permissions(&notary_signing_key_file) {
            eprintln!(
                "{} to set permissions on notary signing key file: {}",
                "Failed".red(),
                e
            );
            return 1;
        }
    } else {
        info!(
            "Ignoring permission checks for {}",
            notary_certificate_file.display()
        );
        info!(
            "Ignoring permission checks for {}",
            notary_signing_key_file.display()
        );
    }
    0
}

pub fn verify_notary_cmd(
    master_verifying_key: &Option<VerifyingKey>,
    notary_certificate: &NotaryCertificateV1,
) -> i32 {
    match notary_certificate.verify(master_verifying_key) {
        Ok(info) => {
            println!("Notary certificate {}", "verified".green());
            println!("Info: {}", info.blue());
            0
        }
        Err(e) => {
            eprintln!("{} to verify notary certificate: {}", "Failed".red(), e);
            1
        }
    }
}

pub fn sign_message_cmd(
    ghost_certificate: GhostkeyCertificateV1,
    ghost_signing_key: &SigningKey,
    message: &[u8],
    output_file: &Path,
) -> i32 {
    if ghost_signing_key.verifying_key() != ghost_certificate.verifying_key {
        eprintln!(
            "{}: Ghost signing key does not match ghost verifying key",
            "Error".red()
        );
        return 1;
    }

    let signature = ghost_signing_key.sign(message);
    let signed_message = SignedMessage {
        certificate: ghost_certificate,
        message: message.to_vec(),
        signature,
    };

    match signed_message.to_file(output_file) {
        Ok(_) => {
            println!("{} written {}", "Signed message", "successfully".green());
            0
        }
        Err(e) => {
            eprintln!("{} to write signed message: {}", "Failed".red(), e);
            1
        }
    }
}

pub fn verify_signed_message_cmd(
    signed_message_file: &Path,
    master_verifying_key: &Option<VerifyingKey>,
    output_file: Option<&Path>,
) -> i32 {
    let signed_message = match SignedMessage::from_file(signed_message_file) {
        Ok(sm) => sm,
        Err(e) => {
            eprintln!("{} to read signed message: {}", "Failed".red(), e);
            return 1;
        }
    };

    match signed_message.certificate.verify(master_verifying_key) {
        Ok(info) => {
            println!("Ghost certificate {}", "verified".green());
            println!("Info: {}", info.blue());

            let verifying_key = signed_message.certificate.verifying_key;
            match verifying_key.verify(&signed_message.message, &signed_message.signature) {
                Ok(_) => {
                    println!("Signature {}", "verified".green());
                    match output_file {
                        Some(file) => {
                            if let Err(e) = fs::write(file, &signed_message.message) {
                                eprintln!("{} to write message to file: {}", "Failed".red(), e);
                                return 1;
                            }
                            println!("Message written to {}", file.display());
                        }
                        None => {
                            println!(
                                "Message: {}",
                                String::from_utf8_lossy(&signed_message.message)
                            );
                        }
                    }
                    0
                }
                Err(e) => {
                    eprintln!("{} to verify signature: {}", "Failed".red(), e);
                    1
                }
            }
        }
        Err(e) => {
            eprintln!("{} to verify ghost certificate: {}", "Failed".red(), e);
            1
        }
    }
}

pub fn generate_ghost_key_cmd(
    notary_certificate: &NotaryCertificateV1,
    notary_signing_key: &RSASigningKey,
    output_dir: &Path,
) -> i32 {
    if notary_signing_key.public_key().unwrap() != notary_certificate.payload.notary_verifying_key {
        eprintln!(
            "{}: Notary signing key does not match notary verifying key",
            "Error".red()
        );
        return 1;
    }

    let (ghost_key_certificate, ghost_key_signing_key) =
        GhostkeyCertificateV1::new(notary_certificate, notary_signing_key);
    let ghost_key_certificate_file = output_dir.join("ghost_key_certificate.pem");
    let ghost_key_signing_key_file = output_dir.join("ghost_key_signing_key.pem");
    if let Err(e) = refuse_existing(&[&ghost_key_signing_key_file, &ghost_key_certificate_file]) {
        eprintln!("{} to generate ghost key: {}", "Failed".red(), e);
        return 1;
    }
    info!(
        "Writing ghostkey certificate to {}",
        ghost_key_certificate_file.display()
    );
    if let Err(e) = write_new_file(&ghost_key_certificate, &ghost_key_certificate_file, false) {
        eprintln!("{} to write ghostkey certificate: {}", "Failed".red(), e);
        return 1;
    }
    println!(
        "{} written {}: {}",
        "Ghost Key certificate",
        "successfully".green(),
        ghost_key_certificate_file.display().to_string().yellow()
    );
    info!(
        "Writing ghostkey signing key to {}",
        ghost_key_signing_key_file.display()
    );
    if let Err(e) = write_new_file(&ghost_key_signing_key, &ghost_key_signing_key_file, true) {
        eprintln!("{} to write ghostkey signing key: {}", "Failed".red(), e);
        return 1;
    }
    if let Err(e) = restrict_to_owner(&ghost_key_signing_key_file) {
        eprintln!(
            "{} to set permissions on ghostkey signing key file: {}",
            "Failed".red(),
            e
        );
        return 1;
    }
    println!(
        "{} written {}: {}",
        "Ghost signing key",
        "successfully".green(),
        ghost_key_signing_key_file.display().to_string().yellow()
    );
    0
}

pub fn verify_ghost_key_cmd(
    master_verifying_key: &Option<VerifyingKey>,
    ghost_certificate: &GhostkeyCertificateV1,
) -> i32 {
    match ghost_certificate.verify(&master_verifying_key.clone()) {
        Ok(info) => {
            println!("Ghost certificate {}", "verified".green());
            println!("Info: {}", info.blue());
            0
        }
        Err(e) => {
            eprintln!("{} to verify ghost certificate: {}", "Failed".red(), e);
            1
        }
    }
}

#[cfg(test)]
mod write_tests {
    use super::*;
    use tempfile::tempdir;

    /// A key that appears after `refuse_existing` looked is still safe.
    #[test]
    fn write_new_file_does_not_replace() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("key.pem");
        fs::write(&file, b"precious").unwrap();
        for private in [true, false] {
            assert!(write_new_file(&SigningKey::generate(&mut OsRng), &file, private).is_err());
            assert_eq!(fs::read(&file).unwrap(), b"precious");
        }
    }
}

#[cfg(test)]
mod resolve_tests {
    use super::*;
    use tempfile::tempdir;

    fn touch(path: &Path) {
        std::fs::write(path, b"placeholder").unwrap();
    }

    #[test]
    fn resolve_prefers_canonical_when_both_exist() {
        let dir = tempdir().unwrap();
        touch(&dir.path().join(NOTARY_CERT_FILENAME));
        touch(&dir.path().join(LEGACY_DELEGATE_CERT_FILENAME));
        let resolved = resolve_notary_file(
            dir.path(),
            NOTARY_CERT_FILENAME,
            LEGACY_DELEGATE_CERT_FILENAME,
        );
        assert_eq!(resolved, dir.path().join(NOTARY_CERT_FILENAME));
    }

    #[test]
    fn resolve_falls_back_to_legacy_filename() {
        let dir = tempdir().unwrap();
        touch(&dir.path().join(LEGACY_DELEGATE_CERT_FILENAME));
        let resolved = resolve_notary_file(
            dir.path(),
            NOTARY_CERT_FILENAME,
            LEGACY_DELEGATE_CERT_FILENAME,
        );
        assert_eq!(resolved, dir.path().join(LEGACY_DELEGATE_CERT_FILENAME));
    }

    #[test]
    fn resolve_returns_canonical_on_not_found() {
        // Nothing exists — return the canonical path so the downstream
        // open() error references the new name, not the legacy one.
        let dir = tempdir().unwrap();
        let resolved = resolve_notary_file(
            dir.path(),
            NOTARY_CERT_FILENAME,
            LEGACY_DELEGATE_CERT_FILENAME,
        );
        assert_eq!(resolved, dir.path().join(NOTARY_CERT_FILENAME));
    }

    #[test]
    fn resolve_handles_signing_key_filename() {
        let dir = tempdir().unwrap();
        touch(&dir.path().join(LEGACY_DELEGATE_SIGNING_KEY_FILENAME));
        let resolved = resolve_notary_file(
            dir.path(),
            NOTARY_SIGNING_KEY_FILENAME,
            LEGACY_DELEGATE_SIGNING_KEY_FILENAME,
        );
        assert_eq!(
            resolved,
            dir.path().join(LEGACY_DELEGATE_SIGNING_KEY_FILENAME)
        );
    }
}

/// Make a signing key file readable and writable only by its owner.
#[cfg(unix)]
fn restrict_to_owner(file_path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(file_path, fs::Permissions::from_mode(0o600))
}

/// Windows has no Unix mode bits: a new file inherits the access rules of its
/// folder. Leave those alone and tell the user, since this is a private key.
#[cfg(not(unix))]
fn restrict_to_owner(file_path: &Path) -> std::io::Result<()> {
    eprintln!(
        "{}: access to {} was not restricted, because ghostkey can only do that on Unix. \
         Anyone who can read its folder can read this private key, so keep it in a folder \
         that only you can read.",
        "warning".yellow(),
        file_path.display(),
    );
    Ok(())
}

/// Fail if anyone but the owner can access a signing key file.
#[cfg(unix)]
fn require_strict_permissions(file_path: &Path) -> Result<(), GhostkeyError> {
    use std::os::unix::fs::PermissionsExt;
    let metadata = fs::metadata(file_path).map_err(|e| GhostkeyError::IOError(e.to_string()))?;
    let mode = metadata.permissions().mode();

    if mode & 0o077 != 0 {
        return Err(format!(
            "The file '{}' has incorrect permissions. \
        It should not be readable or writable by group or others. \
        Use \"chmod 600 {}\" to set the correct permissions.",
            file_path.display(),
            file_path.display()
        )
        .into());
    }
    Ok(())
}

/// There are no mode bits to check here; `restrict_to_owner` has already warned.
#[cfg(not(unix))]
fn require_strict_permissions(_file_path: &Path) -> Result<(), GhostkeyError> {
    Ok(())
}

/// Load every notary signing key under `dir` (recursively) with the
/// certificate beside it, check that they belong together, and sign and
/// verify a throwaway message with each. Writes nothing.
///
/// For checking a directory of keys made by an older `ghostkey` (for example
/// gkapi's notary schedule) before deploying a build that reads them.
/// Signing keys are the `.pem` files whose name starts with
/// `notary_signing_key` (or the legacy `delegate_signing_key`); the
/// certificate is the same name with `signing_key` replaced by `certificate`.
pub fn check_notary_keys_cmd(dir: &Path) -> i32 {
    /// Collects key files under `dir`. Symlinks to files are followed;
    /// symlinks to directories are not, so a link loop (or a link to `/`)
    /// cannot make the walk run forever. Anything skipped is counted, and
    /// makes the check fail: a pass must mean every pair was checked.
    fn walk(dir: &Path, out: &mut Vec<PathBuf>, skipped: &mut usize) -> Result<(), String> {
        let entries = fs::read_dir(dir).map_err(|e| format!("{}: {}", dir.display(), e))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("{}: {}", dir.display(), e))?;
            let path = entry.path();
            let mut file_type = entry
                .file_type()
                .map_err(|e| format!("{}: {}", path.display(), e))?;
            if file_type.is_symlink() {
                file_type = fs::metadata(&path)
                    .map_err(|e| format!("{}: {}", path.display(), e))?
                    .file_type();
                if file_type.is_dir() {
                    eprintln!(
                        "{} {}: symlink to a directory, not followed",
                        "SKIP".red(),
                        path.display()
                    );
                    *skipped += 1;
                    continue;
                }
            }
            if file_type.is_dir() {
                walk(&path, out, skipped)?;
            } else {
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    eprintln!("{} {}: name is not UTF-8", "SKIP".red(), path.display());
                    *skipped += 1;
                    continue;
                };
                if (name.starts_with("notary_signing_key")
                    || name.starts_with("delegate_signing_key"))
                    && name.ends_with(".pem")
                {
                    out.push(path);
                }
            }
        }
        Ok(())
    }
    let mut keys = Vec::new();
    let mut skipped = 0;
    if let Err(e) = walk(dir, &mut keys, &mut skipped) {
        eprintln!("{} to read {}", "Failed".red(), e);
        return 1;
    }
    keys.sort();
    let mut failed = 0;
    for key_path in &keys {
        let name = key_path.file_name().unwrap().to_string_lossy();
        let cert_path = key_path.with_file_name(name.replace("signing_key", "certificate"));
        let check = || -> Result<(), String> {
            let key = RSASigningKey::from_file(key_path).map_err(|e| format!("key: {e}"))?;
            let cert = NotaryCertificateV1::from_file(&cert_path)
                .map_err(|e| format!("certificate {}: {e}", cert_path.display()))?;
            let public = key.public_key().map_err(|e| format!("key: {e}"))?;
            if public != cert.payload.notary_verifying_key {
                return Err("key does not belong to the certificate".into());
            }
            let msg = b"check-notary-keys";
            let sig = ghostkey_lib::util::unblinded_rsa_sign(&key, msg)
                .map_err(|e| format!("signing: {e}"))?;
            cert.payload
                .notary_verifying_key
                .verify_signature(&sig, msg)
                .map_err(|e| format!("verifying: {e}"))
        };
        if let Err(e) = check() {
            failed += 1;
            eprintln!("{} {}: {}", "FAIL".red(), key_path.display(), e);
        }
    }
    println!(
        "{} notary key pairs checked, {} failed, {} entries skipped",
        keys.len(),
        failed,
        skipped
    );
    if keys.is_empty() || failed > 0 || skipped > 0 {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod signing_key_file_tests {
    use super::*;
    use tempfile::tempdir;

    /// Runs every command that writes a signing key, then signs and verifies a
    /// message with the result, on every platform.
    #[test]
    fn key_generation_writes_usable_signing_keys() {
        let dir = tempdir().unwrap();
        let dir = dir.path();

        assert_eq!(generate_master_key_cmd(dir, false), 0);
        let master_key_file = dir.join("master_signing_key.pem");
        let master_key = SigningKey::from_file(&master_key_file).unwrap();

        let info = "test".to_string();
        assert_eq!(generate_notary_cmd(&master_key, &info, dir, false), 0);
        let notary_key_file = dir.join(NOTARY_SIGNING_KEY_FILENAME);
        let notary_key = RSASigningKey::from_file(&notary_key_file).unwrap();
        let notary_cert = NotaryCertificateV1::from_file(&dir.join(NOTARY_CERT_FILENAME)).unwrap();

        assert_eq!(generate_ghost_key_cmd(&notary_cert, &notary_key, dir), 0);
        let ghost_key_file = dir.join("ghost_key_signing_key.pem");
        let ghost_key = SigningKey::from_file(&ghost_key_file).unwrap();
        let ghost_cert =
            GhostkeyCertificateV1::from_file(&dir.join("ghost_key_certificate.pem")).unwrap();

        let master_verifying_key = Some(master_key.verifying_key());
        let signed = dir.join("signed.pem");
        let output = dir.join("message.txt");
        assert_eq!(
            sign_message_cmd(ghost_cert, &ghost_key, b"hello", &signed),
            0
        );
        assert_eq!(
            verify_signed_message_cmd(&signed, &master_verifying_key, Some(&output)),
            0
        );
        assert_eq!(fs::read(&output).unwrap(), b"hello");

        #[cfg(unix)]
        for file in [&master_key_file, &notary_key_file, &ghost_key_file] {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "{}", file.display());
        }
    }

    #[cfg(unix)]
    #[test]
    fn strict_permissions_reject_group_or_other_access() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempdir().unwrap();
        let file = dir.path().join("key.pem");
        fs::write(&file, b"placeholder").unwrap();
        for (mode, accepted) in [(0o600, true), (0o640, false), (0o604, false)] {
            fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
            assert_eq!(
                require_strict_permissions(&file).is_ok(),
                accepted,
                "{mode:o}"
            );
        }
    }
}
