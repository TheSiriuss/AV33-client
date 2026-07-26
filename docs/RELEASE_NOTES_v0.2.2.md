# AV33 Client v0.2.2

## Faster Linux installation

- Re-running the installer now checks the embedded-state executable and skips
  the binary download when the installed version is current.
- New versions use a gzip-compressed transport artifact, reducing the TUI
  download from roughly 66 MB to roughly 23 MB.
- The installer displays download progress instead of appearing idle.
- Download retries and checksum verification remain enabled.

The installed TUI and CLI remain single native ELF files. The compressed files
exist only as release transport artifacts.
