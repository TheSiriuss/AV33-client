#!/usr/bin/env sh
set -eu

repo_root="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
out_dir="${1:-$repo_root/dist/portable}"
sing_box_version="${AV33_SING_BOX_VERSION:-1.13.14}"
sing_box_commit="${AV33_SING_BOX_COMMIT:-25a600db24f7680ad9806ce5427bd0ab8afe1114}"
asset="$repo_root/internal/corebundle/assets/sing-box-linux-amd64"
work="$(mktemp -d "${TMPDIR:-/tmp}/av33-tui-build.XXXXXX")"
cache_dir="${AV33_BUILD_CACHE:-$repo_root/dist/cache/portable}"
source_dir="$cache_dir/sing-box-src-$sing_box_version"

cleanup() {
  rm -rf "$work"
  rm -f "$asset"
}
trap cleanup EXIT HUP INT TERM

for tool in go git; do
  command -v "$tool" >/dev/null 2>&1 || {
    printf 'Required build tool is missing: %s\n' "$tool" >&2
    exit 1
  }
done

mkdir -p "$out_dir" "$(dirname "$asset")" "$cache_dir"
if [ ! -d "$source_dir/.git" ]; then
  rm -rf "$source_dir"
  git clone --depth 1 --branch "v$sing_box_version" https://github.com/SagerNet/sing-box.git "$source_dir"
fi
actual_commit="$(git -C "$source_dir" rev-parse HEAD)"
if [ "$actual_commit" != "$sing_box_commit" ]; then
  printf 'sing-box source commit mismatch: got %s\n' "$actual_commit" >&2
  exit 1
fi

core="$work/sing-box"
build_tags="$(cat "$source_dir/release/DEFAULT_BUILD_TAGS_OTHERS"),with_purego"
shared_ldflags="$(cat "$source_dir/release/LDFLAGS")"
(
  cd "$source_dir"
  CGO_ENABLED=0 GOOS=linux GOARCH=amd64 \
    go build -trimpath -tags "$build_tags" \
    -ldflags "-X github.com/sagernet/sing-box/constant.Version=$sing_box_version $shared_ldflags -s -w -buildid=" \
    -o "$core" ./cmd/sing-box
)
if command -v ldd >/dev/null 2>&1; then
  linked="$(ldd "$core" 2>&1 || true)"
  case "$linked" in
    *"not a dynamic executable"*|*"statically linked"*) ;;
    *)
      printf 'Embedded sing-box is not static: %s\n' "$linked" >&2
      exit 1
      ;;
  esac
fi
cp "$core" "$asset"
chmod 700 "$asset"

tui_output="$out_dir/av33-tui-linux-amd64"
cli_output="$out_dir/av33-cli-linux-amd64"
tui_launcher="$out_dir/AV33-linux-portable.sh"
cli_launcher="$out_dir/AV33-linux-cli-portable.sh"
av33_revision="$(git -C "$repo_root" rev-parse --short=12 HEAD 2>/dev/null || printf unknown)"
build_id="portable-linux-amd64+sing-box-$sing_box_version+av33-$av33_revision"
(
  cd "$repo_root"
  CGO_ENABLED=0 GOOS=linux GOARCH=amd64 \
    go build -buildvcs=false -tags portable -trimpath \
    -ldflags "-s -w -buildid= -X main.buildID=$build_id" \
    -o "$tui_output" ./cmd/av33-tui
)
chmod 755 "$tui_output"
(
  cd "$repo_root"
  CGO_ENABLED=0 GOOS=linux GOARCH=amd64 \
    go build -buildvcs=false -tags portable -trimpath \
    -ldflags "-s -w -buildid= -X main.buildID=$build_id" \
    -o "$cli_output" ./cmd/av33-cli-client
)
chmod 755 "$cli_output"

launcher_stub="$work/launcher.stub"
cat >"$launcher_stub" <<'AV33_LAUNCHER'
#!/bin/sh
set -eu
payload_offset='__________'
root_mode='AV33_ROOT_MODE'

case "$0" in
  /*) self=$0 ;;
  */*) self=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)/$(basename -- "$0") ;;
  *) self=$(command -v "$0" 2>/dev/null || printf '%s' "$0") ;;
esac

needs_root=0
case "$root_mode:${1:-}" in
  always:*|client:connect|client:login) needs_root=1 ;;
esac
if [ "$needs_root" -eq 1 ] && [ "$(id -u)" -ne 0 ]; then
  if command -v sudo >/dev/null 2>&1; then
    exec sudo -- "$self" "$@"
  fi
  printf '%s\n' 'AV33 needs root for the Linux TUN interface. Run this file as root or install sudo.' >&2
  exit 1
fi

temp_base=${TMPDIR:-/tmp}
runtime=$(mktemp -d "$temp_base/av33-portable-$$-XXXXXX")
chmod 700 "$runtime"
trap 'rm -rf -- "$runtime"' EXIT HUP INT TERM
mkdir -m 700 "$runtime/tmp" "$runtime/state" "$runtime/runtime" "$runtime/logs"
binary="$runtime/av33-tui"
tail -c "+$((payload_offset + 1))" "$self" >"$binary"
chmod 700 "$binary"

export AV33_PORTABLE_ROOT="$runtime"
export AV33_PORTABLE_SELF_DELETE="$binary"
export AV33_PORTABLE_HOST="$self"
export AV33_TUI_STATE="$runtime/state/tui.json"
export AV33_LOCAL_STATE="$runtime/state/servers.json"
export AV33_RUNTIME_DIR="$runtime/runtime"
export AV33_LOG_DIR="$runtime/logs"
export TMPDIR="$runtime/tmp"

exec "$binary" "$@"
AV33_LAUNCHER

make_launcher() {
  binary=$1
  output=$2
  mode=$3
  configured_stub="$work/launcher-$mode.stub"
  sed "s/root_mode='AV33_ROOT_MODE'/root_mode='$mode'/" "$launcher_stub" >"$configured_stub"
  launcher_offset=$(wc -c <"$configured_stub" | tr -d '[:space:]')
  launcher_offset_padded=$(printf '%10d' "$launcher_offset")
  sed "s/payload_offset='__________'/payload_offset='$launcher_offset_padded'/" "$configured_stub" >"$output"
  actual_offset=$(wc -c <"$output" | tr -d '[:space:]')
  if [ "$actual_offset" != "$launcher_offset" ]; then
    printf 'Portable launcher offset changed: %s != %s\n' "$actual_offset" "$launcher_offset" >&2
    exit 1
  fi
  cat "$binary" >>"$output"
  chmod 755 "$output"
}

make_launcher "$tui_output" "$tui_launcher" always
make_launcher "$cli_output" "$cli_launcher" client

if command -v sha256sum >/dev/null 2>&1; then
  (cd "$out_dir" && sha256sum "$(basename "$tui_output")" >"$(basename "$tui_output").sha256")
  (cd "$out_dir" && sha256sum "$(basename "$cli_output")" >"$(basename "$cli_output").sha256")
  (cd "$out_dir" && sha256sum "$(basename "$tui_launcher")" >"$(basename "$tui_launcher").sha256")
  (cd "$out_dir" && sha256sum "$(basename "$cli_launcher")" >"$(basename "$cli_launcher").sha256")
else
  hash="$(openssl dgst -sha256 "$tui_output" | sed 's/^.*= //')"
  printf '%s  %s\n' "$hash" "$(basename "$tui_output")" >"$tui_output.sha256"
  hash="$(openssl dgst -sha256 "$cli_output" | sed 's/^.*= //')"
  printf '%s  %s\n' "$hash" "$(basename "$cli_output")" >"$cli_output.sha256"
  hash="$(openssl dgst -sha256 "$tui_launcher" | sed 's/^.*= //')"
  printf '%s  %s\n' "$hash" "$(basename "$tui_launcher")" >"$tui_launcher.sha256"
  hash="$(openssl dgst -sha256 "$cli_launcher" | sed 's/^.*= //')"
  printf '%s  %s\n' "$hash" "$(basename "$cli_launcher")" >"$cli_launcher.sha256"
fi

printf 'Built AV33 TUI: %s\n' "$tui_output"
printf 'Built AV33 CLI: %s\n' "$cli_output"
printf 'Built single-file TUI launcher: %s\n' "$tui_launcher"
printf 'Built single-file CLI launcher: %s\n' "$cli_launcher"
cat "$tui_launcher.sha256"
cat "$cli_launcher.sha256"
