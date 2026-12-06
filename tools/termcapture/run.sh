#!/bin/sh
# Runs TermCapture as its own app, so the Screen Recording permission is its
# own, and prints what it logged. Arguments go to TermCapture, after --repo.
#   tools/termcapture/run.sh [--only <name>,…] [--example <path>] [--no-capture]
set -eu
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
app="$repo/target/termcapture/TermCapture.app"
[ -d "$app" ] || { echo "run.sh: build it first: $here/build.sh" >&2; exit 2; }
mkdir -p "$repo/out/termcapture"
logf="$repo/out/termcapture/last-run.log"
status="$repo/out/termcapture/last-run.status"
: > "$logf"
echo 2 > "$status"
/usr/bin/open -W -n -a "$app" --stdout "$logf" --stderr "$logf" \
    --args --repo "$repo" --status "$status" "$@"
cat "$logf"
exit "$(cat "$status")"
