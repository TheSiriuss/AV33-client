#!/bin/sh
set -eu

repo_root="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
binary="${1:-$repo_root/dist/portable/AV33-linux-tui-x86_64}"

[ -x "$binary" ] || {
  printf 'Zero-file TUI is missing or not executable: %s\n' "$binary" >&2
  exit 2
}
for tool in file gzip ldd sha256sum strace curl od tail; do
  command -v "$tool" >/dev/null 2>&1 || {
    printf 'Zero-file test requires %s\n' "$tool" >&2
    exit 2
  }
done

description="$(file "$binary")"
case "$description" in
  *"ELF 64-bit"*"statically linked"*) ;;
  *)
    printf 'Client is not a static ELF: %s\n' "$description" >&2
    exit 3
    ;;
esac
linked="$(ldd "$binary" 2>&1 || true)"
case "$linked" in
  *"not a dynamic executable"*|*"Not a valid dynamic program"*|*"statically linked"*) ;;
  *)
    printf 'Client has dynamic dependencies: %s\n' "$linked" >&2
    exit 3
    ;;
esac

work="$(mktemp -d "${TMPDIR:-/tmp}/av33-zero-file-test.XXXXXX")"
cleanup() {
  rm -rf "$work"
}
trap cleanup EXIT HUP INT TERM
release="$work/release"
install_dir="$work/install"
mkdir -p "$release" "$install_dir"
asset=AV33-linux-tui-x86_64
cp "$binary" "$release/$asset"
(cd "$release" && {
  sha256sum "$asset" >"$asset.sha256"
  gzip -9 -c "$asset" >"$asset.gz"
  sha256sum "$asset.gz" >"$asset.gz.sha256"
  wc -c <"$asset.gz" | tr -d '[:space:]' >"$asset.gz.size"
})

old="$install_dir/av33-tui"
cp "$binary" "$old"
printf 'old-build' >>"$old"
key=AV33-AAAA-BBBB-CCCC-DDDD-EEEE-FFFF
payload="{\"version\":1,\"session\":{\"key\":\"$key\",\"server_id\":\"av33-primary\",\"protocol_id\":\"trojan-anytls-shadowtls\",\"device_id\":\"zero_file_test\"}}"
printf '%s' "$payload" >>"$old"
length=$(printf '%s' "$payload" | wc -c | tr -d '[:space:]')
for shift in 0 8 16 24; do
  byte=$((length >> shift & 255))
  octal=$(printf '%03o' "$byte")
  printf "\\$octal" >>"$old"
done
printf '%s' 'AV33TUISTATEv1!!' >>"$old"

AV33_RELEASE_BASE="file://$release" \
AV33_INSTALL_DIR="$install_dir" \
AV33_INSTALL_QUIET=1 \
  sh "$repo_root/scripts/install.sh" tui >/dev/null

entries=$(find "$install_dir" -mindepth 1 -maxdepth 1 -printf '%f\n')
[ "$entries" = "av33-tui" ] || {
  printf 'Installer left unexpected files: %s\n' "$entries" >&2
  exit 4
}
tail -c 4096 "$old" | grep -aF "$key" >/dev/null || {
  printf 'Installer did not migrate the embedded key footer\n' >&2
  exit 4
}

rm "$release/$asset" "$release/$asset.gz" "$release/$asset.gz.sha256" "$release/$asset.gz.size"
second_install=$(
  AV33_RELEASE_BASE="file://$release" \
  AV33_INSTALL_DIR="$install_dir" \
  AV33_INSTALL_QUIET=1 \
    sh "$repo_root/scripts/install.sh" tui
)
printf '%s\n' "$second_install" | grep -F 'already current' >/dev/null || {
  printf 'Installer did not skip the current embedded-state binary\n' >&2
  exit 4
}

trace=$(strace -f -e trace=%file,memfd_create "$old" --check 2>&1)
printf '%s\n' "$trace" | grep -F 'memfd_create("av33-runtime"' >/dev/null || {
  printf 'Runtime did not re-exec from memfd\n' >&2
  exit 5
}
printf '%s\n' "$trace" | grep -F 'memfd_create("av33-sing-box"' >/dev/null || {
  printf 'Embedded core did not execute from memfd\n' >&2
  exit 5
}
if printf '%s\n' "$trace" |
  grep -E 'O_WRONLY|O_RDWR|O_CREAT|mkdir(at)?\(|rename(at2)?\(|unlink(at)?\(|truncate\(' >/dev/null; then
  printf 'Runtime performed a filesystem write:\n%s\n' "$trace" >&2
  exit 6
fi

printf 'Zero-file runtime passed: static ELF, footer migrated, memfd runtime/core, no filesystem writes\n'
