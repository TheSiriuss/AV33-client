#!/bin/sh
set -eu

script_url=${AV33_INSTALLER_URL:-https://raw.githubusercontent.com/TheSiriuss/AV33-client/main/scripts/install.sh}
if command -v curl >/dev/null 2>&1; then
  exec sh -c "$(curl -fsSL "$script_url")" sh tui
fi
if command -v wget >/dev/null 2>&1; then
  exec sh -c "$(wget -qO- "$script_url")" sh tui
fi
printf '%s\n' "Install curl or wget and run the installer again." >&2
exit 1
