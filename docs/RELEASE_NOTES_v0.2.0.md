# AV33 Client v0.2.0

This release replaces the Linux shell launchers with native static ELF
executables.

## Linux changes

- `AV33-linux-tui-x86_64` and `AV33-linux-cli-x86_64` are self-contained
  executables.
- The client re-executes itself and the embedded sing-box core from anonymous
  `memfd` descriptors.
- Generated sing-box configuration is passed through standard input.
- Client and core logs stay in bounded memory buffers.
- The invite key and remembered selection are stored in the installed ELF
  footer and migrate during updates.
- Normal runtime creates no config, state, core, log, or temporary AV33 files.

## Verification

The release pipeline checks that the binaries are statically linked, verifies
footer migration through the installer, and traces startup with `strace`. The
test fails on any runtime file creation or write.

Install or update the TUI:

```sh
curl -Ls https://github.com/TheSiriuss/AV33-client/raw/main/i|sh
```

Install or update only the CLI:

```sh
curl -Ls https://github.com/TheSiriuss/AV33-client/raw/main/i|sh -s cli
```
