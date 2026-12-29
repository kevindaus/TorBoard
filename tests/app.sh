#!/usr/bin/env bash
# Opens the real app and waits until its window has reached the running engine.
# Usage: tests/app.sh <program> [screenshot command...]
set -euo pipefail

app=$1
shift
folder=$(mktemp -d)
log=$folder/app.log
TORBOARD_HOME=$folder/data "$app" 2>"$log" &
pid=$!
trap 'kill $pid 2>/dev/null || true' EXIT

for _ in $(seq 60); do
  if grep -q "the window is connected to the running engine" "$log"; then
    if [ $# -gt 0 ]; then
      sleep 3
      "$@"
    fi
    kill -0 $pid
    echo "ok: the app opened and its engine is running"
    exit 0
  fi
  kill -0 $pid 2>/dev/null || break
  sleep 1
done
echo "failed: the app did not open properly. Its messages:"
cat "$log"
exit 1
