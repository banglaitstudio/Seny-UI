#!/usr/bin/env bash
# Starts dist/mac/Seny UI.app, lets it use itself, and fails if something does
# not work. Pictures and the log end up in the folder given.
set -uo pipefail
cd "$(dirname "$0")/.."
out="$PWD/${1:-rehearsal}"
mkdir -p "$out"
before="$(defaults read com.apple.dock autohide 2>/dev/null || echo unset) $(defaults read com.apple.dock autohide-delay 2>/dev/null || echo unset)"
SENY_DATA="$out" "dist/mac/Seny UI.app/Contents/MacOS/Seny" --rehearse > "$out/result.txt" 2>&1 &
pid=$!
(sleep 14; screencapture -x "$out/screen.png" 2>/dev/null) &
for _ in $(seq 120); do
  kill -0 $pid 2>/dev/null || break
  sleep 1
done
if kill -9 $pid 2>/dev/null; then
  echo "FAIL finished in time: stuck after 120 s" >> "$out/result.txt"
fi
wait $pid
code=$?
sleep 3
after="$(defaults read com.apple.dock autohide 2>/dev/null || echo unset) $(defaults read com.apple.dock autohide-delay 2>/dev/null || echo unset)"
if [ "$before" = "$after" ]; then echo "ok   Dock put back: $after"; else echo "FAIL Dock put back: was $before, is $after"; code=1; fi >> "$out/result.txt"
cat "$out/result.txt"
# Shows on the page of the run, also to people who cannot read its log.
if [ -n "${GITHUB_ACTIONS:-}" ]; then
  while IFS= read -r l; do
    case "$l" in FAIL*|crash*|*panicked*) echo "::error title=Mac rehearsal::$l" ;; WARN*) echo "::warning title=Mac rehearsal::$l" ;; esac
  done < "$out/result.txt"
  # The whole result as one note, line breaks written the way GitHub wants them.
  echo "::notice title=Mac rehearsal, $(basename "$out")::$(head -c 6000 "$out/result.txt" | sed 's/%/%25/g' | awk '{printf "%s%%0A", $0}')"
  { echo '```'; cat "$out/result.txt"; echo '```'; } >> "$GITHUB_STEP_SUMMARY"
fi
exit $code
