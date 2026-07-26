#!/usr/bin/env sh
set -eu

binary=${1:?usage: measure-cli-linux.sh BINARY}
output=$(mktemp "${TMPDIR:-/tmp}/av33-cli-output.XXXXXX")
cleanup() {
  rm -f "$output"
}
trap cleanup EXIT HUP INT TERM

start=$(date +%s%N)
"$binary" probe >"$output" &
process=$!
peak_rss=0
peak_anon=0
samples=0
first_ticks=
last_ticks=
while kill -0 "$process" 2>/dev/null; do
  if [ -r "/proc/$process/status" ]; then
    rss=$(awk '/^VmRSS:/ { print $2 }' "/proc/$process/status" 2>/dev/null || printf 0)
    anon=$(awk '/^RssAnon:/ { print $2 }' "/proc/$process/status" 2>/dev/null || printf 0)
    rss=${rss:-0}
    anon=${anon:-0}
    [ "$rss" -le "$peak_rss" ] || peak_rss=$rss
    [ "$anon" -le "$peak_anon" ] || peak_anon=$anon
    if [ -r "/proc/$process/stat" ]; then
      ticks=$(awk '{ print $14 + $15 }' "/proc/$process/stat" 2>/dev/null || printf 0)
      [ -n "$first_ticks" ] || first_ticks=$ticks
      last_ticks=$ticks
    fi
    samples=$((samples + 1))
  fi
  sleep 0.01
done
wait "$process"
end=$(date +%s%N)
elapsed_ms=$(((end - start) / 1000000))
clock_ticks=$(getconf CLK_TCK)
cpu_percent=$(awk -v first="${first_ticks:-0}" -v last="${last_ticks:-0}" \
  -v hz="$clock_ticks" -v milliseconds="$elapsed_ms" \
  'BEGIN { if (milliseconds <= 0) print "0.00"; else printf "%.2f", ((last-first)/hz)/(milliseconds/1000)*100 }')

cat "$output"
printf 'duration_ms=%s\n' "$elapsed_ms"
printf 'peak_rss_kib=%s\n' "$peak_rss"
printf 'peak_anon_kib=%s\n' "$peak_anon"
printf 'cpu_percent=%s\n' "$cpu_percent"
printf 'samples=%s\n' "$samples"
