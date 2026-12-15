---
title: "Data Locations & Resource Limits"
date: 2026-12-03
draft: false
---

Freenet runs a peer in the background. The peer stores contracts, talks to other peers, and uses
some disk, memory, and bandwidth on your machine. This page shows where that data lives and how to
cap what the peer uses.

## Where Freenet stores data

|                                                | macOS                                                           | Linux                    | Windows                                                 |
| ---------------------------------------------- | --------------------------------------------------------------- | ------------------------ | ------------------------------------------------------- |
| Data (contracts, delegates, secrets, database) | `~/Library/Application Support/The-Freenet-Project-Inc.Freenet` | `~/.local/share/freenet` | `%LOCALAPPDATA%\The Freenet Project Inc\Freenet\data`   |
| Configuration (`config.toml`)                  | same directory as data                                          | `~/.config/freenet`      | `%LOCALAPPDATA%\The Freenet Project Inc\Freenet\config` |
| Logs                                           | `~/Library/Logs/freenet`                                        | `~/.local/state/freenet` | `%LOCALAPPDATA%\freenet\logs`                           |

Inside the data directory you'll find `contracts/` (contract code), `delegates/`, `secrets/` (your
keys), `db/` (the database, including contract state), and `wasmtime-cache/` (compiled contract
code).

To see how much space it's using on macOS:

```bash
du -sh ~/Library/Application\ Support/The-Freenet-Project-Inc.Freenet
```

Logs look after themselves: old files are deleted automatically after 72 hours, and the log
directory is capped at 512 MB.

## Limiting upload speed

The quickest way is the **Upload limit** control on your peer's dashboard at
<http://127.0.0.1:7509/>. It applies immediately, without a restart.

## Changing other settings

Freenet writes a `config.toml` in the configuration directory above, and reads it on every start.
Edit that file, then restart the peer.

- **Edit the generated file, don't write your own.** A partial `config.toml` fails to parse and the
  peer refuses to start.
- **Never list a setting twice.** If a line with that name already exists, change its value. Add a
  line only if it is missing. A duplicate stops the peer from starting.
- **Check your change after restarting.** Freenet may rewrite the file, which removes comments, and
  a misspelled setting name is dropped without an error.
- **If the peer refuses to start**, rename `config.toml` to `config.toml.bak` and restart. Freenet
  writes a fresh one with default settings. Contracts and keys in the default folders are kept, but
  any settings you had changed (including a telemetry preference or custom folders) need to be applied
  again from the backup.

Restart the peer after editing:

- **macOS (Freenet.app):** click the rabbit in the menu bar and choose **Restart**.
- **Linux, or a macOS install via `install.sh`:** `freenet service restart` (for a system-wide Linux
  install, `sudo systemctl restart freenet`).
- **Windows:** restart Freenet from the tray icon.

Most settings also exist as command-line flags if you run `freenet network` yourself; see
`freenet network --help`. The background service set up by the installer passes no flags, so use
the dashboard or `config.toml` for it.

## Telemetry {#telemetry}

<a id="turn-off-telemetry"></a>

Node telemetry is **off by default**. If you choose to opt in, your peer sends its public IP
address and port, public key, peer connections, contract keys, OS/architecture, version, and
operation timings over HTTPS to the public dashboard at
[telemetry.freenet.org](https://telemetry.freenet.org/). Contract content is never sent.

You can change telemetry at any time:

- **Node dashboard:** open your local dashboard (`http://127.0.0.1:7509/`), go to the
  **Diagnostics** tab, toggle telemetry on or off, and restart your peer (the card shows when a
  restart is pending).
- **Config file (`config.toml`):** add or update `telemetry-enabled` with the other top-level
  settings (above the first `[section]` header if the file has one), then restart your peer:

  ```toml
  telemetry-enabled = true   # or false to turn it off
  ```

  If `config.toml` already has a `telemetry-enabled` line, edit it instead of adding a second line.
  A duplicate stops the peer from starting. After restarting, the peer logs either
  `Telemetry reporting enabled` or `Telemetry reporting is off`.

- **Command line / environment (manual runs):** pass `--telemetry-enabled` or
  `--telemetry-enabled=false`, or set `FREENET_TELEMETRY_ENABLED=true` / `false`. Passing `false`
  is saved to `config.toml`; passing `true` turns telemetry on for that run without replacing a
  saved `telemetry-enabled = false`.

## Resource limits

These are the settings worth knowing about. The names on the left are the `config.toml` keys. Note
the mixed dashes and underscores, and copy them exactly. Defaults can change between releases.

| Setting                     | What it limits                                                                                                                                                                                                                                                                   | Default                                                                               |
| --------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| `total_bandwidth_limit`     | Upload, in bytes per second, across all connections. This is the setting the dashboard control writes.                                                                                                                                                                           | No cap up to version 0.2.171; later versions cap ordinary peers at 1 MB/s             |
| `max-hosting-storage`       | Bytes of contract state the peer keeps for the network. Past it, contracts are evicted least-useful-first. A value of exactly `1073741824` is treated as unset. If you raise it, keep it a few GB below the disk ceiling, or the node may refuse new writes instead of evicting. | Based on system RAM, at most 1 GB                                                     |
| `hosting-disk-pct`          | A second ceiling, covering contract state, code and compile cache: this fraction of the space Freenet already uses plus the free space on the disk.                                                                                                                              | `0.5`                                                                                 |
| `max-hosting-disk`          | Hard cap for that disk ceiling.                                                                                                                                                                                                                                                  | 32 GB                                                                                 |
| `hosting-mem-share`         | Share of memory (at least 64 MB) that hosted contracts may hold in RAM; past it, contracts are evicted. Later versions count at most 512 MB of memory on ordinary peers.                                                                                                         | `0.125`                                                                               |
| `module-cache-budget-bytes` | Memory for cached compiled contract code. Delegates get a further quarter of this.                                                                                                                                                                                               | Based on system RAM up to version 0.2.171; later versions use 64 MB on ordinary peers |
| `max-number-of-connections` | Most peer connections the node keeps.                                                                                                                                                                                                                                            | `64` (gateways `200`)                                                                 |
| `min-number-of-connections` | Peer connections the node tries to maintain. Lowering it reduces idle bandwidth.                                                                                                                                                                                                 | `25`                                                                                  |

To limit upload, use `total_bandwidth_limit`. The similarly named `bandwidth_limit` is a
per-connection setting and does not cap the total. In versions after 0.2.171, setting it also
switches off the default total cap.

### Example: a lighter peer on a laptop

Set these in the generated `config.toml`, changing a line if it is already there and adding it if
not:

```toml
max-hosting-storage = 268435456   # 256 MB of contract state
min-number-of-connections = 10
max-number-of-connections = 40
total_bandwidth_limit = 500000    # 500 kB/s total upload
```

All sizes are in bytes. A peer configured this way still works, it just hosts less for other people
and contributes less to the network.

## Related

- [Uninstalling Freenet](/uninstall/) if you want it gone entirely.
- [Matrix chat](https://matrix.to/#/#freenet-locutus:matrix.org) if something here doesn't match
  what you see.
