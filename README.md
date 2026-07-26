# AV33 Client

AV33 is a portable VPN client with three interfaces:

| Edition | Platform | Best for |
| --- | --- | --- |
| Native GUI | Windows 10/11 x86_64 | Everyday desktop use |
| TUI | Linux x86_64 | Interactive terminal use |
| CLI | Linux x86_64 | Servers, scripts, and minimal terminals |

All editions unlock the locations and protocol profiles available to an AV33
invite key. The current client supports VLESS REALITY, Hysteria2, Trojan,
Shadowsocks 2022, and AmneziaWG 2 profiles when the target platform has the
required native tunnel support.

## Download

### Windows GUI

Download the latest single-file executable:

```powershell
curl.exe -fL https://github.com/TheSiriuss/AV33-client/releases/latest/download/AV33-windows-x86_64.exe -o AV33.exe
```

Run `AV33.exe`. Windows requests administrator permission because the client
creates a system TUN interface.

### Linux TUI

Install the interactive terminal client:

```sh
curl -Ls https://github.com/TheSiriuss/AV33-client/raw/main/i|sh
```

Then run:

```sh
av33-tui
```

The installer first compares the release checksum with the executable already
installed on the machine, including executables with an embedded invite-key
footer. An up-to-date installation completes without downloading the binary.
Updates use a gzip-compressed transport artifact, reducing the TUI download
from roughly 66 MB to roughly 23 MB, and show download progress.

### Linux CLI

Install only the plain command-line client:

```sh
curl -Ls https://github.com/TheSiriuss/AV33-client/raw/main/i|sh -s cli
```

Then inspect the commands:

```sh
av33 --help
```

Use `all` instead of `tui` or `cli` to install both Linux editions.

## Screenshots

### Native Windows GUI

![AV33 native Windows GUI](docs/images/windows-gui.png)

The native Rust/Iced interface provides location selection, live latency,
protocol switching, themes, diagnostics, and include/exclude split tunneling.
The atlas map supports pan, zoom, server markers, and country hover.

### Linux TUI

![AV33 Linux TUI](docs/images/linux-tui.png)

The TUI starts with a focused invite-key screen and then presents three fixed
areas for locations, protocols, and connection state.

![AV33 Linux TUI unlock screen](docs/images/linux-tui-unlock.png)

## Portable State

The Windows release is one `AV33.exe` with the GUI, local backend, sing-box,
Xray, and Wintun embedded.

- The invite key and remembered client settings are stored in a footer inside
  the executable itself.
- No persistent configuration directory is created beside `AV33.exe`.
- Runtime binaries, generated configs, and logs are extracted below `%TEMP%`
  while AV33 is running and removed on a normal exit.
- A force-killed process can leave a temporary runtime directory, but it does
  not create a permanent sidecar beside the executable.

The Linux TUI and CLI releases are static native ELF executables. They do not
extract runtime files:

- the executable and embedded sing-box core run from anonymous Linux memfd
  descriptors;
- the generated VPN configuration is passed to sing-box through stdin;
- client and core logs stay in a bounded in-memory buffer;
- the invite key and remembered selection are stored in the installed ELF
  footer;
- no `/tmp/av33-*`, config, state, core, or log file is created while running.

## TUI Controls

| Key | Action |
| --- | --- |
| Type normally | Enter the invite key on the unlock screen |
| `Ctrl+V` / `Shift+Insert` | Paste a key, including into an empty field |
| `Backspace` / `Delete` | Remove key characters without breaking automatic hyphens |
| `Tab` / `Shift+Tab` | Move between locations, protocols, and connection |
| `j` / `k` | Change the current selection |
| `i` | Focus the invite-key field |
| `u` | Unlock available locations |
| `c` | Connect |
| `d` | Disconnect |
| `r` | Refresh status and latency |
| `q` | Disconnect and quit |

## CLI Examples

```sh
av33 login --key AV33-...
av33 servers
av33 profiles --server av33-primary
av33 probe --server all
av33 connect --server av33-primary --protocol vless-reality
```

`connect` stays in the foreground. Press `Ctrl+C` to stop the tunnel cleanly.

## Verify Downloads

Every release contains `SHA256SUMS.txt`, and the Linux installer verifies the
individual `.sha256` file before installing an executable.

```sh
sha256sum -c SHA256SUMS.txt
```

On Windows:

```powershell
Get-FileHash .\AV33-windows-x86_64.exe -Algorithm SHA256
```

## Build

Build and test the public Go clients:

```sh
go test ./...
./scripts/build-tui-linux.sh
```

The Rust GUI source is under `desktop-iced`. A source-only build without the
embedded production runtime can be checked with:

```sh
cargo check --locked --manifest-path desktop-iced/Cargo.toml
```

Production Windows packaging embeds the client runtime and protocol cores
through the private release pipeline.

## Source Boundary

This repository contains the user-facing GUI/TUI/CLI source, local tunnel
runner, profile/configuration builders, tests, and reproducible Linux packaging
scripts.

Invite issuance and storage, device-concurrency enforcement, aggregate
per-key rate limiting, server provisioning, deployment credentials, payment
processing, and production monitoring remain private. See
[`docs/OPEN_SOURCE_BOUNDARY.md`](docs/OPEN_SOURCE_BOUNDARY.md).

## License

Public client source files are licensed under the
[Mozilla Public License 2.0](LICENSE).
