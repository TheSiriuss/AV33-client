# AV33 Client v0.1.0

This is the first unified public client release.

## Editions

- `AV33-windows-x86_64.exe`: native Rust/Iced GUI for Windows 10/11.
- `AV33-linux-tui-x86_64.sh`: interactive Linux terminal client.
- `AV33-linux-cli-x86_64.sh`: minimal Linux command-line client.

## Highlights

- Single-file portable distributions for every published edition.
- Invite-key unlock with multiple locations and protocol selection.
- VLESS REALITY through Xray plus Hysteria2, Trojan, Shadowsocks 2022, and
  AmneziaWG 2 profile support.
- Whole-system TUN mode and Windows include/exclude split tunneling.
- Native atlas map with live server latency in the Windows GUI.
- Static, responsive Linux TUI that works in ordinary ANSI terminals.
- Script-friendly Linux CLI with foreground tunnel lifecycle.
- SHA-256 checksums for every release artifact.

## Portable Behavior

The Windows GUI stores its remembered key and client settings inside the EXE.
It extracts runtime components into `%TEMP%` while running and removes them on
a normal exit. The Linux launchers use a private temporary runtime tree and
also clean it on normal exit.

## Installation

Windows GUI:

```powershell
curl.exe -fL https://github.com/TheSiriuss/AV33-client/releases/latest/download/AV33-windows-x86_64.exe -o AV33.exe
```

Linux TUI:

```sh
curl -fsSL https://raw.githubusercontent.com/TheSiriuss/AV33-client/main/scripts/install.sh | sh -s -- tui
```

Linux CLI:

```sh
curl -fsSL https://raw.githubusercontent.com/TheSiriuss/AV33-client/main/scripts/install.sh | sh -s -- cli
```

## Requirements

- Windows GUI: Windows 10/11 x86_64 and administrator permission.
- Linux editions: Linux x86_64, a TUN-capable kernel, and root or `sudo` for
  connecting the system tunnel.
