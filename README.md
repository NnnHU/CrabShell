<p align="center">
  <img src="docs/logo.png" alt="CrabShell Logo" width="96" />
</p>

<h1 align="center">CrabShell (蟹壳)</h1>

<p align="center">
  <strong>A fast, lightweight cross-platform Rust terminal &amp; SFTP workspace.</strong><br/>
  English &nbsp;|&nbsp; <a href="README_ZH.md">简体中文</a>
</p>

---

CrabShell is a native desktop terminal emulator and dual-pane SFTP client written in Rust.
It ships with a modern two-tier workbench layout, an original Crab-Shell emblem, **6 built-in
window skins** (including **Deep Sea** and Chinese **Ink Wash / 水墨宣纸**), SSH port forwarding,
jump hosts, multi-protocol support, and `.xts` / `.xsh` session import &amp; export for smooth
migration.

![CrabShell Deep Sea default window](docs/window.png)

<details>
<summary><strong>Preview: Chinese Ink Wash (水墨宣纸) Skin &amp; Dual-Pane SFTP</strong></summary>

#### Ink Wash (水墨宣纸) Skin
![CrabShell Ink Wash skin](docs/ink_wash.png)

#### Dual-Pane SFTP File Manager
![CrabShell dual-pane SFTP window](docs/files.png)

</details>

---

## Features

- **6 Built-in Skins, 8 Terminal Palettes &amp; 15 UI Languages**
  - Window skins: `Deep Sea (Dark)` *(default)*, `Coral Slate (Light)`, `Ink Wash · 水墨宣纸`, `Midnight Ink · 松烟夜墨`, `Celadon · 天青瓷`, and `Nordic Frost · 极光蓝` — switchable in one click from the top header, status bar, `View → Skin`, or visual skin cards in `Appearance &amp; Options`.
  - Terminal palettes: `CrabShell Deep Sea`, `Ink Wash Paper`, `Pine Ink Dark`, `One Dark`, `Dracula`, `Nord`, `Solarized Dark`, and `Paper Light`.
  - UI languages (`Auto` OS detection or live switch via `View → Language` / `Options`): **English, 简体中文, 繁體中文, 日本語, 한국어, Español, Français, Deutsch, Português, Русский, Italiano, Türkçe, Polski, Nederlands, Bahasa Indonesia**.
- **Multi-Protocol Terminal Emulator**
  - Local PTY shells (`bash`, `zsh`, `fish`, PowerShell), **SSH2** (`russh`), standalone **SFTP**, **Telnet** (RFC 854 IAC NAWS negotiation), and Unix **Serial** consoles (`/dev/tty*` raw `termios`).
  - Full 24-bit TrueColor, bold/italic, CJK double-width glyphs, emoji, seamless box drawing, scrollback, mouse reporting, bracketed paste, and `Ctrl+Click` URL launching.
- **Terminal Productivity**
  - Floating `Ctrl+Shift+F` search bar (plain text or regex, case sensitivity, match counter &amp; navigation).
  - Configurable cursor style (`Block` / `Beam` / `Underline`) and optional keyword highlighting (`ERROR`, `WARN`, `OK`, etc.).
  - ANSI-stripped session logging (`File → Start/Stop Logging` with a status bar `REC` badge).
  - Per-session startup commands, Quick Commands snippet bar, command broadcast to all tabs in a pane, drag-to-reorder pill tabs, and draggable split-pane dividers.
- **SSH Security, Tunnels &amp; Tools**
  - Password, private key file, passphrase, `ssh-agent`, multi-step keyboard-interactive, **SSH Agent Forwarding** (Unix), **Jump Host** (`ProxyJump` chaining), and **HTTP CONNECT / SOCKS5** proxy support.
  - **Local (`-L`), Remote (`-R`), and Dynamic SOCKS5 (`-D`)** port forwarding — saved per session or managed live in the **SSH Tunnels** activity rail pane.
  - Built-in `Tools` suite: import from `~/.ssh/config`, **SSH Key Generator** (`Ed25519` / `ECDSA` / `RSA 4096`), and **`known_hosts` Host Key Manager**.
- **Dual-Pane SFTP File Manager**
  - Reuses a single cached SFTP session with 128 KB streaming chunks, `Ctrl`/`Shift` multi-select, recursive folder upload/download/delete, `Resume / Overwrite / Cancel` conflict handling, sortable `Name / Size / Modified / Perms` columns, `Hide .*` dotfiles toggle, inline `chmod` editor, drag-and-drop upload, and remote file editing with automatic re-upload on save.
- **Session Storage &amp; `.xts` / `.xsh` Migration**
  - Saved locally in `~/.config/crabshell/sessions.json` and `settings.json`; passwords and passphrases stay strictly in the OS keyring (GNOME Keyring, macOS Keychain, Windows Credential Manager).
  - `File → Import…` / `Export…` supports `.xts` ZIP archives, `.xsh` session files, `.qbl` quick commands, and native `.json` bundles (with UTF-8 ZIP flag `0x0800`).

---

## Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `Alt+D` | Focus Quick-Connect Omnibox |
| `Alt+N` / `Alt+P` | New session / Edit current session properties |
| `Alt+M` | Toggle Session Manager sidebar |
| `Ctrl+Alt+F` | Open / close Dual-Pane SFTP window |
| `Ctrl+Shift+F` | Search in terminal buffer (regex &amp; case toggle) |
| `Shift+Alt+N` / `Ctrl+Alt+T` | New local tab / Duplicate current terminal |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / Previous tab |
| `Alt+1`..`Alt+9` | Switch directly to tab 1–9 |
| `Ctrl+Shift+R` / `Alt+C` | Reconnect / Disconnect |
| `Ctrl+Shift+C` / `Ctrl+Shift+V` | Copy / Paste (`Cmd+C/V` on macOS) |
| `Ctrl+Shift++` / `Ctrl+Shift+-` / `Ctrl+Shift+0` | Zoom terminal font size (`Cmd+±` on macOS) |
| `Alt+Enter` | Toggle full screen |

---

## Download &amp; Building

### Prebuilt Artifacts (GitHub Actions)
- Every push to `main` automatically builds and tests Linux, macOS, and Windows binaries via [.github/workflows/build.yml](.github/workflows/build.yml) and uploads them as downloadable **Actions Artifacts**.
- Pushing a version tag (e.g. `git tag v0.1.0 && git push origin v0.1.0`) automatically publishes a **GitHub Release** with packaged archives for all three platforms.

### Build from Source
Requires **Rust 1.89+** (edition 2024).

On Ubuntu / Debian, install windowing &amp; OpenGL development headers first:
```sh
sudo apt-get update
sudo apt-get install -y libxkbcommon-dev libwayland-dev libx11-dev libx11-xcb-dev \
  libxcb1-dev libgl1-mesa-dev libegl1-mesa-dev libssl-dev pkg-config
```

Then build and run:
```sh
cargo build --release
./target/release/crabshell
```

**Environment overrides:**
- `CRABSHELL_RENDERER=glow|wgpu` — On Linux, `glow` (OpenGL) is default for low memory usage (~74 MB) with automatic re-exec fallback to `wgpu`; macOS and Windows default to `wgpu`.
- `CRABSHELL_METRICS=1` — Prints per-second frame times, throughput, and RSS memory to stderr.
- `CRABSHELL_KNOWN_HOSTS=/path/to/known_hosts` — Override the SSH known hosts file.

---

## Testing

Run all unit tests (`crabcore` + `crabshell`):
```sh
cargo test --release --workspace
```

Run real OpenSSH integration tests (shell, host-key mismatch rejection, SFTP single/recursive/chmod/resume transfers, and Local `-L` port forwarding) using the bundled throwaway `sshd` helper:
```sh
tools/sshd-test.sh start
CRABSHELL_SSH_TEST_KEY=/tmp/crabshell-sshd/client_ed25519 \
CRABSHELL_SSH_TEST_USER=$USER \
    cargo test -p crabcore --release --test ssh_local -- --ignored --nocapture
tools/sshd-test.sh stop
```

---

## Project Structure

```text
.
├── Cargo.toml                  # Workspace manifest (release LTO + strip)
├── LICENSE                     # MIT License
├── README.md / README_ZH.md    # Documentation (English & Simplified Chinese)
├── .github/workflows/build.yml # Cross-platform CI build, test, artifact & release workflow
├── core/                       # `crabcore` — headless core library (zero GUI deps)
│   ├── src/
│   │   ├── terminal/           # alacritty_terminal wrapper, xterm key encoder, 8 palettes
│   │   ├── ssh/                # SFTP streaming/recursive ops & -L/-R/-D port forwarding
│   │   ├── ssh.rs              # russh client, jump host, proxy, agent forwarding, known_hosts
│   │   ├── net.rs              # Telnet (RFC 854) & Unix Serial (termios) backends
│   │   ├── pty.rs              # Local PTY backend (portable-pty)
│   │   └── output.rs           # Async output buffer
│   └── tests/ssh_local.rs      # Real local sshd integration test suite
├── app/                        # `crabshell` — native eframe/egui desktop application
│   ├── assets/                 # Embedded Crab-Shell icon & JetBrains Mono fonts (OFL 1.1)
│   └── src/                    # Workbench UI, 6 skins, SFTP panel, .xts/.xsh transfer, SSH tools
├── docs/                       # Logo & screenshots
└── tools/                      # Local sshd & X11/Xephyr verification helpers
```

---

## Current Limitations

- **Not yet implemented:** FTP/FTPS, ZMODEM (`rz`/`sz`), Kerberos/FIDO2 authentication, legacy SCP, Windows COM serial ports, and Windows OpenSSH named-pipe agent forwarding.
- **Platform verification:** UI and live SSH/SFTP/tunnel flows have been extensively verified on Ubuntu Linux; macOS and Windows GUI binaries are built via CI and have not yet been verified on physical hosts.

---

## License &amp; Disclaimer

- Licensed under the [MIT License](LICENSE). Bundled `JetBrains Mono` fonts are licensed under the [SIL Open Font License 1.1](app/assets/fonts/OFL.txt).
- **Disclaimer:** CrabShell is an independent open-source project and is not affiliated with, endorsed by, or sponsored by NetSarang Computer, Inc. Xshell and Xftp are registered trademarks of their respective owners; `.xts` / `.xsh` import and export are provided solely for user data interoperability.
