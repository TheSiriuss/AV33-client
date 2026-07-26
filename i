#!/bin/sh
set -eu

component=${1:-tui}
printf '%s\n' "Checking the latest AV33 client..."
installer=$(curl -fsSL --retry 4 --retry-delay 1 --connect-timeout 15 https://raw.githubusercontent.com/TheSiriuss/AV33-client/main/scripts/install.sh)
exec sh -c "$installer" sh "$component"
