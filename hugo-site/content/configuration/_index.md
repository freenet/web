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

<!-- River's "Back up identity" dialog links to #back-up-and-restore. Do not rename that anchor. -->

## Back up, restore or move to another computer {#back-up-and-restore}

Everything your Freenet apps keep for you, including your River rooms and your identity in each one,
is in the data folder in the table above. Copy that folder and you have backed up all of it. If you
moved it (with `--data-dir`, or to another drive on Windows), copy the folder where the files really
are. The `riverctl` command-line tool keeps its rooms somewhere else, so this folder does not
include them.

These folders are often hidden. To open one, paste its path into the address bar on Windows, use
**Go > Go to Folder** in the macOS Finder, or press Ctrl+L in most Linux file managers. The data
folder has `secrets` and `db` folders inside.

### Stop and start Freenet

Stop Freenet before you copy or replace the folder. A copy made while it runs may be damaged.

If you have the River desktop app, quit it first (**Quit** in its tray icon's menu, or **Quit
River** in its settings), because closing the window may leave it running. Keep it closed while
Freenet is stopped: opening it can start Freenet.

| How Freenet runs                                                    | Stop                                     | Start                                     |
| ------------------------------------------------------------------- | ---------------------------------------- | ----------------------------------------- |
| With a Freenet icon in the menu bar or system tray (macOS, Windows) | **Stop** in the icon's menu              | **Start** in the same menu                |
| With no icon (Linux, some Macs)                                     | `freenet service stop`                   | `freenet service start`                   |
| Linux, if `/etc/systemd/system/freenet.service` exists              | `sudo systemctl stop freenet`            | `sudo systemctl start freenet`            |
| Linux, as a runit or OpenRC service (Void, Alpine, Gentoo)          | `sudo ~/.local/bin/freenet service stop` | `sudo ~/.local/bin/freenet service start` |
| In a terminal, started by hand                                      | Ctrl+C in that terminal                  | The command you used                      |

If you have `doas` instead of `sudo`, as on Alpine, use that in the commands on this page.

To check that it has stopped, reload <http://127.0.0.1:7509/> (or your own port, if you changed it).
The page must no longer open.

### Back up

1. Stop Freenet.
2. Copy the whole data folder somewhere safe. It contains your private keys, so anyone who has the
   copy can act as you.
3. Start Freenet again, unless you are moving to another computer.

Make a fresh copy now and then. A newer River may not be able to read a very old one.

If you used `freenet secrets` to move Freenet's master key to the system keychain or a systemd
credential, the folder does not contain that key and is not a complete backup. Use **Back up
identity** in River for each room instead. That covers River rooms only, not the data of other apps.

### Restore, or move to another computer

Use the same operating system on both computers. Keep your copy, the old computer's data and the
`.old` folder from step 2 until you have seen your rooms on the new one.

1. Install Freenet on the new computer, the same version or newer. If River there already has rooms,
   save them now with **Back up identity**: they will not be in the restored copy. The same goes for
   anything you have saved in other Freenet apps there. Then stop Freenet.
2. Rename its data folder (add `.old`), then copy your backup into its place under the original
   name. Do not merge the two folders: each is encrypted with its own key.
3. On macOS, delete `config.toml` from the restored folder. It names folders on the old computer,
   and Freenet does not start if they are missing. Freenet writes a new one with the default
   settings, so set again anything you had changed, such as an upload limit or telemetry.
4. Start Freenet. In River, your rooms are in the list with the same identities.
5. If you saved rooms in step 1, import only the ones that are not in the list, with **Import ID**
   (in the River desktop app, **Settings > Identity > Import identity**). Importing a room that is
   already there replaces your identity from the old computer.

If the Linux service runs as another user (`User=` in `freenet.service`, or `SERVICE_USER=` in
`/etc/sv/freenet/run` or `/etc/runit/sv/freenet/run` for runit and `/etc/freenet/openrc-supervisor`
for OpenRC), the data folder is in that user's home folder, and the restored files must belong to
that user.

### Keep Freenet off on the old computer

After a move, do not run Freenet on both computers. They would use the same network identity, and a
room you join on one would not appear on the other. Freenet starts by itself when you log in or
start the computer, so turn that off on the old one. None of these steps deletes your data.

If the old computer has the River desktop app, first untick **Start River when I log in** (in its
tray icon's menu or its settings), then quit it, and do not open it there again. Otherwise it can
start Freenet.

Then:

- **Mac with a Freenet icon in the menu bar:** choose **Quit** in its menu, then run
  `rm -f ~/Library/LaunchAgents/org.freenet.Freenet.plist` in Terminal. That file is what starts
  Freenet at login.
- **Linux, if `/etc/systemd/system/freenet.service` exists:** run
  `sudo systemctl disable --now freenet`.
- **Linux, as a runit or OpenRC service:** run
  `sudo ~/.local/bin/freenet service disable --system`. The service stays installed, but the peer
  stays off, even after a reboot.
- **Windows, other Linux computers, and Macs with no icon:** run
  `freenet service uninstall --keep-data`.

### Move with one encrypted file instead

`freenet secrets export` writes your apps' private data (keys, room list, settings) to one small
file protected by a passphrase. It holds no folder names from the old computer. Rooms and other
shared data are fetched again from the network.

Use this to move now, not as a backup to keep. The file does not include the app code that reads
your data, so after a River update a saved file may no longer bring your rooms back.

1. On the old computer, open River and check that your rooms load. Then quit the River desktop app
   if you have it, and stop Freenet.
2. Run the export command. It asks for a passphrase once, without showing it or asking you to repeat
   it. If you mistype or forget it, the file cannot be opened.
3. Copy `freenet-backup.fnsx` to the new computer, which must use the same operating system. Install
   Freenet there, the same version or newer. Start it once, then stop it. Do not open River yet.
4. Run the import command from the folder that holds the file, then start Freenet and open River.
   Keep the old computer's data until all your rooms appear, and keep Freenet off there, as
   described above.

On Linux:

    # on the old computer
    freenet secrets export --local --secrets-dir ~/.local/share/freenet/secrets --db-dir ~/.local/share/freenet/db --out freenet-backup.fnsx
    # on the new one
    freenet secrets import --secrets-dir ~/.local/share/freenet/secrets --db-dir ~/.local/share/freenet/db freenet-backup.fnsx

On macOS and Windows, use the `secrets` and `db` folders inside your data folder, and put each path
in double quotes because it contains spaces. Inside quotes, write `$HOME` instead of `~` on a Mac,
and `$env:LOCALAPPDATA` instead of `%LOCALAPPDATA%` in Windows PowerShell. If the Linux service runs
as another user, run the commands as that user, with that user's folders.

If you have already opened River on the new computer, the imported rooms do not appear in its list
unless you add `--overwrite` to the import command. That hides any rooms River already had there,
and replaces matching data of other apps. So first save those rooms with **Back up identity**, stop
Freenet, and copy the new computer's data folder. After the import, bring back only the rooms that
are not in the list.

### If you use Freenet on a website

There is no folder on your computer to copy. Install Freenet and, before you open River on your
computer, choose **Account > Move to my peer** in the Freenet bar on that website, then confirm on
the page that opens. If you have already opened River on your computer, even with no rooms in it,
the moved rooms do not appear in its list: use **Back up identity** for each room instead. Keep the
website's access key until you have seen all your rooms on your computer.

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
- **Linux, or a macOS install via `install.sh`:** `freenet service restart`. For a system-wide
  systemd service, run `sudo systemctl restart freenet`. For a runit or OpenRC service, run
  `sudo ~/.local/bin/freenet service restart`.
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
| `max-hosting-storage`       | Bytes of contract state the peer keeps for the network. Past it, contracts are evicted least-useful-first. A value of exactly `1073741824` is treated as unset. If you raise it, keep it a few GB below the disk ceiling, or the node may refuse new writes instead of evicting. | Same as `max-hosting-disk` (up to 0.2.172: based on system RAM, at most 1 GB)         |
| `hosting-disk-pct`          | A second ceiling, covering contract state, code and compile cache: this fraction of the space Freenet already uses plus the free space on the disk.                                                                                                                              | `0.5`                                                                                 |
| `max-hosting-disk`          | Hard cap for that disk ceiling.                                                                                                                                                                                                                                                  | 5 GB on ordinary peers, 32 GB on gateways and hosted servers (32 GB on all peers up to 0.2.174)|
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
