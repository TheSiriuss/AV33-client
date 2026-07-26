#!/bin/sh
set -eu

component=${1:-tui}
installer=$(curl -fsSL https://raw.githubusercontent.com/TheSiriuss/AV33-client/main/scripts/install.sh)
exec sh -c "$installer" sh "$component"
