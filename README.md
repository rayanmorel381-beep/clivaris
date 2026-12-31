<h1 align="center"><img src="assets/brand/Clivaris-Spectre-Nocturne.png" width="320" alt="Clivaris"></h1>

<p align="center"><strong>Interactive terminals for Rust applications</strong></p>

<p align="center">
  <img alt="Rust edition 2021" src="https://img.shields.io/badge/Rust-2021-C96D43?style=flat-square&amp;logo=rust&amp;logoColor=white&amp;labelColor=202632">
  <img alt="Version 0.1.0" src="https://img.shields.io/badge/version-0.1.0-397BB7?style=flat-square&amp;labelColor=202632">
  <img alt="Release type: documentation preview" src="https://img.shields.io/badge/release-docs%20preview-128478?style=flat-square&amp;labelColor=202632">
</p>

<p align="center">
  <a href="#terminal">Terminal</a> ·
  <a href="#workspace">Workspace</a> ·
  <a href="#integration">Integration</a> ·
  <a href="#release">Release</a>
</p>

---

Clivaris gives Rust applications an interactive console. Users can edit commands, browse earlier sessions and review proposed file changes without leaving the terminal.

> **Documentation preview**<br>
> This crates.io package describes the project. The CLI and Rust API are still private.

## Terminal

Use `/theme` to list the ten built-in palettes and `/theme ubuntu` to recolor the terminal and its logo immediately. Clivaris remembers the selection. Use `/theme default` to restore Spectre Nocturne. Set `CLIVARIS_THEME` to a theme name or a JSON palette path to override it at startup.

Use `/background` to list backgrounds. Try `/background aurore` with `/theme titane`, or use `/background auto` to follow the current palette. Use `/background black` to restore the default black background or `/background solid` for the theme’s solid color. Kitty displays the themed PNG symbol. Other terminals display the name in the terminal font. The background choice persists independently of the theme.

In a renderer console, you can open a module, check its version and return to the main prompt. The application supplies the commands. Clivaris handles keyboard input and redraws the screen when the window changes size.

```text
❯ open engine
  opened module 'engine'.

engine ❯ version
  enginerenderer 0.0.1

engine ❯ back
  back to root namespace
```

The command history keeps your unfinished line intact while you look up a previous command.

## Workspace

The development CLI combines session management with file review. Its commands are specific to that application.

| View | What you can do |
| :--- | :--- |
| **Sessions** | Filter previous conversations, resume one or start fresh with `/new`. |
| **Changes** | Open `/diff` to inspect affected files and review individual edits. |
| **Permissions** | Check the proposed action, its target and the reason for approval before deciding. |
| **Diagnostics** | Open `/params` to inspect the values supplied at launch. |

## Integration

The host application reads terminal events, updates its state and draws the next frame. It controls which commands are available and how they run.

- **OmniFile** reads and writes structured data.
- **Logaris** records structured diagnostic events.

The terminal works independently of the conversation interface. Applications that enable model responses supply their own connector. Clivaris ships without an inference model.

## Release

Version **0.1.0** contains this guide and the files Cargo needs to build its documentation. The archive excludes the application source, tests, local dependencies and user data.

## Rights

All rights reserved. This documentation grants no license to the private implementation.

## Launch and keyboard controls

Run `clivaris` in a terminal. **Ctrl+Q** quits from any view, including dialogs. Drag with the left mouse button to select text, then press Ctrl+C to copy or Esc to clear the selection. Clipboard support uses wl-copy, xclip or xsel. Without a selection, Ctrl+C clears the current input and Ctrl+D deletes the character under the cursor. Press Esc to cancel phone setup. Press F2 to select text using the terminal, then press F2 again to restore mouse clicks. The console also accepts `/quit`.

The terminal and desktop menu are available even with `--no-default-features`. The desktop launcher runs `clivaris-projets`. Use `clivaris desktop` to open the Zenity menu explicitly. With no arguments, Clivaris selects the menu in a graphical session when both streams are detached and standard input is a character device such as `/dev/null`. Files and pipes keep text mode. Explicit commands take precedence.

Use the arrow keys or Page Up and Page Down to browse help. Clicking a command prepares it for editing. Press Enter to run it.

| Task | Commands |
| --- | --- |
| Help and status | `/help`, `/commands`, `/about`, `/version`, `/status`, `/quit` |
| Preferences | `/config`, `/params`, `/reload`, `/theme`, `/background`, `/logs info`, `/perm` |
| Sessions | `/sessions`, `/sessions list`, `/history`, `/search text`, `/new`, `/clear`, `/reset` |
| Files | `/pwd`, `/cd folder`, `/ls`, `/tree`, `/find name`, `/open path`, `/read file` |
| Tracked changes | `/changes`, `/diff`, `/undo`, `/redo`, `/revert` |
| AI | `/model` shows the active connector's model. Start with `cargo run -- ai`. |

`/reload` refreshes permissions, theme and background. `/open` reads a text file or switches folders. Reads are limited to 1 MiB. File searches inspect at most 10,000 entries and show up to 500 results. Change commands only affect operations recorded by Clivaris in this session.

`/save` creates a JSON file in the application data directory. `/sessions list` shows saved paths. Use `/export session.json` for a new file of your choice. Saved commands and output may contain sensitive information. `/import session.json` replaces the conversation and input history without replaying tool calls, permissions or disk changes. Sessions are limited to 8 MiB. In the interactive terminal, `/search` without text opens the search prompt, `/import` without a path opens the session picker, and `/revert` asks for confirmation before restoring tracked files.

## Phone control

The current phone integration supports Android through ADB and [scrcpy](https://github.com/Genymobile/scrcpy). No Clivaris app is required on the phone. The amd64 package includes scrcpy. On other architectures, install a recent version on the computer.

### USB

Connect a data cable, enable USB debugging, unlock the phone and verify the computer's fingerprint. Run `/usb` for control or `/usb screen` for viewing only. Check the model and serial, then press Y to allow or Esc to cancel. With multiple phones, use `/usb control SERIAL` or `/usb screen SERIAL`. Close the screen window or unplug the cable to stop. USB works independently of Tailscale.

### Wireless

1. Connect the phone and computer to Tailscale. Register the phone with `/mobile ALIAS TAILSCALE_IP`. This grants no incoming access.
2. On the phone, connect to Wi-Fi and open Developer options → Wireless debugging → Pair device with pairing code.
3. In Clivaris, type `/phone` or `/phone ALIAS` if several phones are registered. Click Pairing port and enter the number after the colon in the pairing dialog. Click Pairing code and enter the six digits in the masked field. Tab switches fields and Ctrl+A selects the current value. Press Enter to continue. Keep the code out of the command line. If already paired, press S or click Already paired.
4. Return to Wireless debugging. Enter the connection port under IP address and port. It differs from the pairing port. Press Y to allow or N to cancel. Only the screen opens in a separate window.
5. For subsequent sessions, use `/phone` or `/phone ALIAS`. Clivaris checks the active ADB connection, retries the last verified port, then looks for the matching wireless debugging service over mDNS. On Linux, Clivaris also asks Avahi via busctl for the paired phone’s service on the local network. Older profiles can use a single unambiguous entry from ADB’s known hosts. If discovery is unavailable, enter the current connection port. Connections always use the selected peer’s verified Tailscale IP. Press Y to control the phone.
6. If automatic detection fails, enter the current connection port. For a phone paired before this update, choose Already paired first. Use `/phone ALIAS pair` to repeat pairing. The profile stores the last authorized connection port and the pairing service ID when available. It never saves the pairing code. Use `/screen ALIAS PORT` to view only or `/control ALIAS PORT` to supply a port directly.

**Debugging grants the computer broad access.** View-only mode restricts the scrcpy window. Other ADB permissions still apply. To revoke access, forget the computer in Wireless debugging or revoke USB debugging authorizations and disable debugging. Removing the Clivaris profile alone does not revoke Android authorization.

### Optional computer screen access from a phone

Choose Screen permissions and then Share this computer with a phone, or use `clivaris share ALIAS screen` or `clivaris share ALIAS control` after granting the corresponding screen permission. The computer must confirm each session. Open the temporary HTTP address in the phone browser and enter the one-time code within two minutes. Tailscale encrypts the connection. The listener binds to the computer's Tailscale IPv4 address and accepts only the selected peer. The browser loads local noVNC modules. Closing or revoking the session stops sharing. Phone profiles have no SSH access.

## Linux peers

Install the same package on each computer with `sudo apt install ./clivaris-projets.deb` from the package directory. Connect both machines to Tailscale. For incoming SSH connections, enable OpenSSH with SFTP and an Ed25519 host key. Tailscale SSH can intercept connections and ignore OpenSSH keys. Limit incoming access to the intended peers and ports in Tailscale and the firewall. Clivaris leaves these rules unchanged and installs no permanent server.

Run `clivaris remote --help` or `/remote` for commands. Inside the console, use `/remote NAME` or shortcuts such as `/devices`, `/peers`, `/pull` and `/push`. Use `/remote open`, `/remote status` and `/remote permissions` to distinguish them from local commands. Quote paths containing spaces.

### Pairing and incoming permissions

On each computer, choose Export my pairing card, send the public file to the other person and verify its fingerprint separately. Choose Pair a device to import the peer's card. Aliases are local. For example, run these commands in a shell.

```sh
clivaris devices
clivaris invite my-card.json
clivaris pair laptop received-card.json
clivaris peers
clivaris permissions
```

Inside Clivaris, supply the independently verified fingerprint with `/pair ALIAS FILE --fingerprint FINGERPRINT`. Use `invite --port NUMBER --host-key PUBLIC_FILE my-card.json` for custom SSH settings. A card contains the Linux account, Tailscale identity and IPv4 address, port and public login and host keys. Protect the unencrypted private key under `~/.local/share/clivaris/devices`. Pair again after a key, account or address change.

Pairing grants no incoming permissions. Choose Grant access or run `clivaris grant laptop read`. Each new SSH mode replaces the previous mode for future connections.

| Mode | Access |
| --- | --- |
| read | Read account files via SFTP |
| write | Read, modify and delete files within Linux permissions |
| terminal | Interactive account shell |
| full | SFTP, terminal and account commands |

The OpenSSH entry in `~/.ssh/authorized_keys` binds the key to the peer's Tailscale IP. These modes do not isolate the account. Even read access can expose private keys and secrets. Write and terminal access may let the peer take over the account or change permissions. Use a dedicated Linux account when appropriate.

`clivaris revoke laptop` removes the local grant. `clivaris unpair laptop` also unmounts and removes the profile. Existing SSH sessions, other credentials and local copies remain valid. Revoke on both machines to remove access in both directions.

### Screen sharing

Pair both ways and open graphical sessions on both computers. Each direction has independent permissions. Even full SSH access grants no screen access by default.

1. On the host, choose Screen permissions or run `clivaris grant laptop screen` for view-only access or `clivaris grant laptop control` for keyboard and mouse control.
2. On the laptop, run `clivaris screen desktop` or `clivaris control desktop`. Give the displayed code to the host.
3. On the host, run `clivaris share laptop CODE`. Verify the peer and mode before confirming. Wayland may ask for keyboard and mouse access in both modes. The host blocks input in view-only mode.
4. Close the viewer or click Stop sharing. Changing permissions also ends sharing. `clivaris revoke laptop screen` removes screen rights while preserving SSH access.

The console equivalents are `/screen`, `/control` and `/share`. The code identifies the mode and the viewer's temporary TCP port. It expires after two minutes. Tailscale and the firewall must allow the host to reach the viewer on this port. Both peers verify signatures with their paired keys. VNC uses a private Unix socket. Clipboard sharing is disabled. Control grants the rights of the graphical session.

### Files and remote terminals

| Command | Action |
| --- | --- |
| `clivaris rename laptop office` | Rename a disconnected profile and its local copies |
| `clivaris diagnose laptop` | Check Tailscale, peer identity and mount |
| `clivaris transfers laptop` | Show transfer history, excluding dry runs |
| `clivaris connect laptop` | Mount the peer via SSHFS and select it |
| `clivaris usr laptop` | Open remote files in the local file manager |
| `clivaris dev laptop` | Open a remote terminal, like `clivaris terminal laptop` |
| `clivaris root laptop` | Request sudo with full access, subject to remote policy |
| `clivaris status` | List profiles, incoming permissions and mounts |
| `clivaris open /path` | Select a remote directory or omit the path for the mount root |
| `clivaris projects` | List subdirectories of the selection |
| `clivaris pull --dry-run` | Preview a download |
| `clivaris pull` | Download into a peer-specific folder under ~/Clivaris |
| `clivaris push` | Upload local changes |
| `clivaris disconnect laptop` | Unmount files without revoking access |

Transfers accept a path and `--device ALIAS`. Clivaris compares contents against the last shared state. It skips deletions, links, empty directories, some secrets and caches. These exclusions do not limit direct access. Reconcile conflicts manually and avoid concurrent edits during file-by-file transfers. SSHFS attempts to reconnect after interruptions. Close files before unmounting. Interactive shells do not survive disconnection.

## Development

The default build enables `remote`. Workspace and AI tools are compiled without a Cargo feature. The `remote` feature adds peer and phone commands, desktop actions and HTTP transport. AI mode is selected with `clivaris ai`.

Use `cargo run --no-default-features` for the local core and append `-- desktop` for the menu. The old cli and terminal features have been removed. Use remote in place of client.

The library uses `#![no_std]` and Primaris allocation APIs directly. Its portable modules provide configuration, session data, permission evaluation, logging, parameters, LLM requests and terminal input parsing. With `remote`, the library also provides HTTP request handling through a caller-supplied loopback listener. It does not open operating-system sockets or assume a global allocator.

The `clivaris` executable uses `std` for the terminal, desktop integration, files, processes, networking and host application state. Its internal presentation and event interfaces are not part of the portable library API. The only Cargo features are `default` and `remote`; no `std` feature is required.

Check the portable library independently of the executable:

```sh
cargo check --lib --target x86_64-unknown-none
cargo check --lib --target x86_64-unknown-none --no-default-features
cargo clippy --lib -- -D warnings
cargo test --all-features
cargo test --no-default-features
```

The bare-metal target must be installed before running the first two commands.

The terminal embeds 480 × 480 PNG logos. Set `CLIVARIS_LOGO=off` to keep the text banner and background without sending the Kitty logo. Graphical backgrounds use 4 KiB chunks. Generate GLB assets with `cargo run --manifest-path tools/brand/Cargo.toml --release -- output-directory`. Omit the directory to write into project assets.

Build the Ubuntu package with `bash partage/construire` and run `cargo test --all-features`. The package includes local TigerVNC 1.16.2 helpers for X11 and Wayland and depends on tigervnc-viewer. For development, put x0vncserver or w0vncserver and the viewer on PATH. The build verifies TigerVNC sources using SHA-256 and requires CMake, dpkg-dev, curl and development headers for X11, PipeWire, Wayland, GLib, PAM, JPEG, pixman, zlib, xkbcommon and UUID. The package documentation includes the sources and build script.
