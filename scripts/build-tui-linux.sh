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

for tool in go git gzip; do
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
    *"not a dynamic executable"*|*"Not a valid dynamic program"*|*"statically linked"*) ;;
    *)
      printf 'Embedded sing-box is not static: %s\n' "$linked" >&2
      exit 1
      ;;
  esac
fi
cp "$core" "$asset"
chmod 700 "$asset"

tui_output="$out_dir/AV33-linux-tui-x86_64"
cli_output="$out_dir/AV33-linux-cli-x86_64"
rm -f \
  "$out_dir/av33-tui-linux-amd64" \
  "$out_dir/av33-tui-linux-amd64.sha256" \
  "$out_dir/av33-cli-linux-amd64" \
  "$out_dir/av33-cli-linux-amd64.sha256" \
  "$out_dir/AV33-linux-portable.sh" \
  "$out_dir/AV33-linux-cli-portable.sh" \
  "$out_dir/AV33-linux-portable.sh.sha256" \
  "$out_dir/AV33-linux-cli-portable.sh.sha256"
av33_revision="$(git -C "$repo_root" rev-parse --short=12 HEAD 2>/dev/null || printf unknown)"
build_id="zero-file-linux-amd64+sing-box-$sing_box_version+av33-$av33_revision"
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

for binary in "$tui_output" "$cli_output"; do
  if command -v file >/dev/null 2>&1; then
    file_output="$(file "$binary")"
    case "$file_output" in
      *"ELF 64-bit"*"statically linked"*) ;;
      *)
        printf 'Portable client is not a static ELF: %s\n' "$file_output" >&2
        exit 1
        ;;
    esac
  fi
  if command -v ldd >/dev/null 2>&1; then
    linked="$(ldd "$binary" 2>&1 || true)"
    case "$linked" in
      *"not a dynamic executable"*|*"Not a valid dynamic program"*|*"statically linked"*) ;;
      *)
        printf 'Portable client has dynamic dependencies: %s\n' "$linked" >&2
        exit 1
        ;;
    esac
  fi
done

if command -v sha256sum >/dev/null 2>&1; then
  (cd "$out_dir" && sha256sum "$(basename "$tui_output")" >"$(basename "$tui_output").sha256")
  (cd "$out_dir" && sha256sum "$(basename "$cli_output")" >"$(basename "$cli_output").sha256")
else
  hash="$(openssl dgst -sha256 "$tui_output" | sed 's/^.*= //')"
  printf '%s  %s\n' "$hash" "$(basename "$tui_output")" >"$tui_output.sha256"
  hash="$(openssl dgst -sha256 "$cli_output" | sed 's/^.*= //')"
  printf '%s  %s\n' "$hash" "$(basename "$cli_output")" >"$cli_output.sha256"
fi

gzip -9 -n -c "$tui_output" >"$tui_output.gz"
gzip -9 -n -c "$cli_output" >"$cli_output.gz"
wc -c <"$tui_output.gz" | tr -d '[:space:]' >"$tui_output.gz.size"
printf '\n' >>"$tui_output.gz.size"
wc -c <"$cli_output.gz" | tr -d '[:space:]' >"$cli_output.gz.size"
printf '\n' >>"$cli_output.gz.size"
if command -v sha256sum >/dev/null 2>&1; then
  (cd "$out_dir" && sha256sum "$(basename "$tui_output").gz" >"$(basename "$tui_output").gz.sha256")
  (cd "$out_dir" && sha256sum "$(basename "$cli_output").gz" >"$(basename "$cli_output").gz.sha256")
else
  hash="$(openssl dgst -sha256 "$tui_output.gz" | sed 's/^.*= //')"
  printf '%s  %s\n' "$hash" "$(basename "$tui_output").gz" >"$tui_output.gz.sha256"
  hash="$(openssl dgst -sha256 "$cli_output.gz" | sed 's/^.*= //')"
  printf '%s  %s\n' "$hash" "$(basename "$cli_output").gz" >"$cli_output.gz.sha256"
fi

printf 'Built zero-file AV33 TUI ELF: %s\n' "$tui_output"
printf 'Built zero-file AV33 CLI ELF: %s\n' "$cli_output"
cat "$tui_output.sha256"
cat "$cli_output.sha256"
cat "$tui_output.gz.sha256"
cat "$cli_output.gz.sha256"
