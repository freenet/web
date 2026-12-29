# Ghostkey CLI

A command-line interface for managing [ghost keys](https://freenet.org/ghostkey/) and certificates
in the [Freenet](https://freenet.org/) ecosystem.

## What are Ghost Keys?

Ghost keys are a cryptographic mechanism used in Freenet to provide anonymous, unlinkable donations.
They allow donors to prove they have made a donation without revealing their identity or linking
multiple donations together. Ghost keys are created through a multi-step process involving master
keys, notary certificates, and finally the ghost key itself. (The notary certificate was called
"delegate certificate" before 0.2.0; see freenet/web#24.)

## Purpose of Ghost Keys

1. **Anonymity**: Donors can prove they've made a donation without revealing their identity.
2. **Verifiability**: The system can verify that a donation has been made without knowing who made
   it.

This CLI tool provides the necessary utilities to manage the entire lifecycle of ghost keys, from
generating master keys to creating and verifying ghost key certificates.

## Features

- Generate master keys
- Create and verify notary certificates
- Generate and verify ghost key certificates
- Sign messages with ghost keys
- Verify signed messages

## Installation

To install the Ghostkey CLI, you need to have Rust and Cargo installed on your system:

```bash
curl https://sh.rustup.rs -sSf | sh
```

Then, you can build and install the CLI using:

```bash
cargo install ghostkey
```

On Windows, install Rust from [rustup.rs](https://rustup.rs/) instead of using the `curl` command.
The CLI restricts the signing key files it creates to your user account only on Linux and macOS. On
Windows it prints a warning instead, and the files get the access rules of the folder they are in, so
keep them in a folder that only you can read.

## Usage

```bash
$ ghostkey -h
Usage: ghostkey [COMMAND]

Commands:
  generate-master-key  Generate a new master keypair
  generate-notary      Generates a new notary signing key and certificate
  verify-notary        Verifies a notary certificate using the master verifying key
  generate-ghost-key   Generates a ghost key from a notary signing key
  verify-ghost-key     Verifies a ghost key certificate using the master verifying key
  help                 Print this message or the help of the given subcommand(s)

The legacy spellings `generate-delegate`, `verify-delegate`,
`--delegate-certificate`, and `--delegate-dir` are still accepted as
deprecated aliases and print a warning on use. They will be removed in a
future release. See freenet/web#24.

Options:
  -h, --help     Print help
  -V, --version  Print version

ghostkey <subcommand> --help
```

The `generate-*` commands never replace a key: they refuse to run if a file they would write already
exists in `--output-dir`. To generate a new one there, move the old files elsewhere first.

## Examples

1. Verify a ghost key certificate:

   ```
   ghostkey verify-ghost-key --ghost-certificate ./ghost-key/ghost_key_certificate.pem
   ```

2. Sign a message:

   ```
   ghostkey sign-message --ghost-certificate ./ghost-key/ghost_key_certificate.pem --ghost-signing-key ./ghost-key/ghost_key_signing_key.pem --message-file ./message.txt --output ./signed_message.pem
   ```

   `--message-file` fails if the file cannot be read. To sign a short text instead, use
   `--message "Hello, World!"`. If the text given to `--message` is the name of an existing file, that
   file's contents are signed. The output says which was signed.

3. Verify a signed message:
   ```
   ghostkey verify-signed-message --signed-message ./signed_message.pem --master-verifying-key ./master-keys/master_verifying_key.pem
   ```

This script will run through various scenarios to ensure the CLI is functioning correctly.

## License

This project is licensed under the
[GNU Affero General Public License v3.0](https://www.gnu.org/licenses/agpl-3.0.html).
