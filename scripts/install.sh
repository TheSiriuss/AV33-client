#!/bin/sh
set -eu

component=${1:-all}
repository=${AV33_REPOSITORY:-TheSiriuss/AV33-client}
version=${AV33_VERSION:-latest}
install_dir=${AV33_INSTALL_DIR:-/usr/local/bin}
cli_target="$install_dir/av33"
tui_target="$install_dir/av33-tui"

case "$component" in
  all|tui|cli) ;;
  *)
    printf 'Usage: install.sh [all|tui|cli]\n' >&2
    exit 2
    ;;
esac

if [ "$(uname -s)" != "Linux" ]; then
  printf '%s\n' "AV33 Linux installer supports Linux only." >&2
  exit 1
fi

case "$(uname -m)" in
  x86_64|amd64)
    cli_asset=AV33-linux-cli-x86_64
    tui_asset=AV33-linux-tui-x86_64
    ;;
  *)
    printf 'Unsupported CPU architecture: %s\n' "$(uname -m)" >&2
    exit 1
    ;;
esac

if [ -n "${AV33_RELEASE_BASE:-}" ]; then
  release_base=${AV33_RELEASE_BASE%/}
elif [ "$version" = "latest" ]; then
  release_base="https://github.com/$repository/releases/latest/download"
else
  release_base="https://github.com/$repository/releases/download/$version"
fi

work=$(mktemp -d "${TMPDIR:-/tmp}/av33-install.XXXXXX")
cleanup() {
  rm -rf "$work"
}
trap cleanup EXIT HUP INT TERM

download_quiet() {
  source_url=$1
  destination=$2
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL --retry 4 --retry-delay 1 --connect-timeout 15 "$source_url" -o "$destination"
  elif command -v wget >/dev/null 2>&1; then
    wget -q -O "$destination" "$source_url"
  else
    printf '%s\n' "Install curl or wget and run the installer again." >&2
    exit 1
  fi
}

download_payload() {
  source_url=$1
  destination=$2
  label=$3
  printf 'Downloading %s...\n' "$label"
  if command -v curl >/dev/null 2>&1; then
    if [ "${AV33_INSTALL_QUIET:-0}" = "1" ]; then
      curl -fsSL --retry 4 --retry-delay 1 --connect-timeout 15 "$source_url" -o "$destination"
    else
      curl -fL --progress-bar --retry 4 --retry-delay 1 --connect-timeout 15 "$source_url" -o "$destination"
    fi
  elif command -v wget >/dev/null 2>&1; then
    if [ "${AV33_INSTALL_QUIET:-0}" = "1" ]; then
      wget -q -O "$destination" "$source_url"
    else
      wget -O "$destination" "$source_url"
    fi
  else
    printf '%s\n' "Install curl or wget and run the installer again." >&2
    exit 1
  fi
}

sha256_file() {
  path=$1
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$path" | awk '{ print $1 }'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$path" | awk '{ print $1 }'
  elif command -v openssl >/dev/null 2>&1; then
    openssl dgst -sha256 "$path" | sed 's/^.*= //'
  else
    printf '%s\n' "No SHA-256 tool is available; refusing an unverified install." >&2
    exit 1
  fi
}

sha256_stream() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum | awk '{ print $1 }'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 | awk '{ print $1 }'
  elif command -v openssl >/dev/null 2>&1; then
    openssl dgst -sha256 | sed 's/^.*= //'
  else
    printf '%s\n' "No SHA-256 tool is available; refusing an unverified install." >&2
    exit 1
  fi
}

portable_base_size() {
  file=$1
  size=$(wc -c <"$file" | tr -d '[:space:]')
  magic=$(tail -c 16 "$file" 2>/dev/null || true)
  if [ "$magic" != "AV33TUISTATEv1!!" ]; then
    printf '%s\n' "$size"
    return 0
  fi
  length=$(tail -c 20 "$file" 2>/dev/null | head -c 4 | od -An -tu4 | tr -d '[:space:]')
  case "$length" in
    ''|*[!0-9]*)
      printf '%s\n' "$size"
      return 0
      ;;
  esac
  if [ "$length" -le 0 ] || [ "$length" -gt 1048576 ]; then
    printf '%s\n' "$size"
    return 0
  fi
  total=$((length + 20))
  if [ "$total" -gt "$size" ]; then
    printf '%s\n' "$size"
    return 0
  fi
  printf '%s\n' $((size - total))
}

installed_matches() {
  target=$1
  expected=$2
  [ -f "$target" ] || return 1
  size=$(wc -c <"$target" | tr -d '[:space:]')
  base_size=$(portable_base_size "$target")
  if [ "$base_size" = "$size" ]; then
    actual=$(sha256_file "$target")
  else
    actual=$(head -c "$base_size" "$target" | sha256_stream)
  fi
  [ "$actual" = "$expected" ]
}

preserve_embedded_state() {
  old_file=$1
  new_file=$2
  [ -f "$old_file" ] || return 0
  size=$(wc -c <"$old_file" | tr -d '[:space:]')
  base_size=$(portable_base_size "$old_file")
  [ "$base_size" -lt "$size" ] || return 0
  tail -c $((size - base_size)) "$old_file" >>"$new_file"
}

install_asset() {
  asset=$1
  target=$2
  checksum="$work/$asset.sha256"
  download_quiet "$release_base/$asset.sha256" "$checksum"
  expected=$(awk 'NR == 1 { print $1 }' "$checksum" | tr 'A-F' 'a-f')
  if [ "${#expected}" -ne 64 ]; then
    printf 'AV33 checksum metadata is invalid for %s.\n' "$asset" >&2
    exit 1
  fi
  if installed_matches "$target" "$expected"; then
    printf 'AV33 is already current: %s\n' "$target"
    return 0
  fi

  compressed="$work/$asset.gz"
  compressed_checksum="$work/$asset.gz.sha256"
  if command -v gzip >/dev/null 2>&1 &&
    download_quiet "$release_base/$asset.gz.sha256" "$compressed_checksum" 2>/dev/null; then
    compressed_expected=$(awk 'NR == 1 { print $1 }' "$compressed_checksum" | tr 'A-F' 'a-f')
    download_payload "$release_base/$asset.gz" "$compressed" "$asset (compressed)"
    compressed_actual=$(sha256_file "$compressed")
    if [ "$compressed_actual" != "$compressed_expected" ]; then
      printf 'AV33 compressed checksum verification failed for %s.\n' "$asset" >&2
      exit 1
    fi
    gzip -dc "$compressed" >"$work/$asset"
  else
    download_payload "$release_base/$asset" "$work/$asset" "$asset"
  fi

  actual=$(sha256_file "$work/$asset")
  if [ "$actual" != "$expected" ]; then
    printf 'AV33 checksum verification failed for %s.\n' "$asset" >&2
    exit 1
  fi
  chmod 755 "$work/$asset"
  preserve_embedded_state "$target" "$work/$asset"
  if [ "$(id -u)" -eq 0 ]; then
    mkdir -p "$install_dir"
    install -m 0755 "$work/$asset" "$target"
  elif command -v sudo >/dev/null 2>&1; then
    sudo mkdir -p "$install_dir"
    sudo install -m 0755 "$work/$asset" "$target"
  else
    printf '%s\n' "sudo is required to install AV33 into $install_dir." >&2
    exit 1
  fi
}

case "$component" in
  all)
    install_asset "$cli_asset" "$cli_target"
    install_asset "$tui_asset" "$tui_target"
    printf '%s\n' "AV33 CLI installed: $cli_target"
    printf '%s\n' "AV33 TUI installed: $tui_target"
    ;;
  cli)
    install_asset "$cli_asset" "$cli_target"
    printf '%s\n' "AV33 CLI installed: $cli_target"
    ;;
  tui)
    install_asset "$tui_asset" "$tui_target"
    printf '%s\n' "AV33 TUI installed: $tui_target"
    ;;
esac
