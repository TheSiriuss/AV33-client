#!/usr/bin/env sh
set -eu

binary=${1:?usage: measure-linux-client.sh BINARY [SECONDS]}
duration=${2:-10}
motion=${AV33_MEASURE_MOTION:-1}
transcript=$(mktemp "${TMPDIR:-/tmp}/av33-metrics.XXXXXX")
controller=

cleanup() {
  if [ -n "$controller" ]; then
    kill -TERM "$controller" 2>/dev/null || true
    wait "$controller" 2>/dev/null || true
  fi
  rm -f "$transcript"
}
trap cleanup EXIT HUP INT TERM

if ! command -v script >/dev/null 2>&1; then
  printf '%s\n' "measure-linux-client.sh requires the util-linux script command." >&2
  exit 1
fi

AV33_TUI_DISABLE_MOTION=$([ "$motion" = "0" ] && printf 1 || printf 0) \
  TERM=xterm-256color COLORTERM=truecolor \
  script -q -c "stty cols 118 rows 36; exec '$binary'" "$transcript" >/dev/null 2>&1 &
controller=$!

sleep 2
process=$controller
depth=0
while [ "$depth" -lt 8 ]; do
  child=$(ps -o pid= --ppid "$process" | awk 'NR == 1 { print $1 }')
  [ -n "$child" ] || break
  process=$child
  depth=$((depth + 1))
done

if [ ! -r "/proc/$process/stat" ]; then
  printf '%s\n' "Could not locate the measured AV33 process." >&2
  exit 1
fi

clock_ticks=$(getconf CLK_TCK)
start_ticks=$(awk '{ print $14 + $15 }' "/proc/$process/stat")
peak_rss=0
peak_anon=0
peak_file=0
samples=0
elapsed=0
while [ "$elapsed" -lt "$duration" ]; do
  rss=$(awk '/^VmRSS:/ { print $2 }' "/proc/$process/status")
  anon=$(awk '/^RssAnon:/ { print $2 }' "/proc/$process/status")
  file=$(awk '/^RssFile:/ { print $2 }' "/proc/$process/status")
  rss=${rss:-0}
  anon=${anon:-0}
  file=${file:-0}
  if [ "$rss" -gt "$peak_rss" ]; then
    peak_rss=$rss
  fi
  if [ "$anon" -gt "$peak_anon" ]; then
    peak_anon=$anon
  fi
  if [ "$file" -gt "$peak_file" ]; then
    peak_file=$file
  fi
  samples=$((samples + 1))
  sleep 1
  elapsed=$((elapsed + 1))
done
end_ticks=$(awk '{ print $14 + $15 }' "/proc/$process/stat")
cpu_percent=$(awk -v delta="$((end_ticks - start_ticks))" -v hz="$clock_ticks" -v seconds="$duration" \
  'BEGIN { printf "%.2f", (delta / hz / seconds) * 100 }')

printf 'pid=%s\n' "$process"
printf 'command=%s\n' "$(tr '\000' ' ' <"/proc/$process/cmdline")"
printf 'duration_seconds=%s\n' "$duration"
printf 'motion=%s\n' "$motion"
printf 'peak_rss_kib=%s\n' "$peak_rss"
printf 'peak_anon_kib=%s\n' "$peak_anon"
printf 'peak_file_kib=%s\n' "$peak_file"
printf 'cpu_percent=%s\n' "$cpu_percent"
printf 'samples=%s\n' "$samples"
