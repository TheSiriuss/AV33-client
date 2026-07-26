# AV33 Client v0.2.3

## Terminal-independent progress

- Installation progress is now calculated by the installer from downloaded
  bytes instead of relying on curl's terminal-specific progress renderer.
- The installer always reports four stages: check, download, verify, and
  install.
- Current installations finish with an explicit `already current` result.

The installed Linux client remains one native ELF file.
