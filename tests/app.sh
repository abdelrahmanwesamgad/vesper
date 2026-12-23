#!/bin/bash
# Starts Vesper with scripted plans and uses it like a person. Only for GitHub's Macs, see app.swift.
[ "$GITHUB_ACTIONS" = true ] || { echo "only for GitHub's Macs"; exit 2; }
cd "$(dirname "$0")" || exit 1
swiftc -swift-version 5 app.swift -o "$RUNNER_TEMP/app" || exit 1
export VESPER_CODEX=$PWD/fake-codex
export FAKE_PLANS='[[{"kind":"click","at":"Pay now"}],[{"kind":"click","at":"Delete account"}],[{"kind":"highlight","at":"Button Bold","text":"Press this"}]]'
open -a Safari "$PWD/page.html"
/Applications/Vesper.app/Contents/MacOS/Vesper & # not `open`: this way it has the shell's Accessibility
sample $! 12 -file "$RUNNER_TEMP/start.txt" >/dev/null 2>&1 & # what a slow start is busy with
"$RUNNER_TEMP/app"; code=$?
tail -20 ~/Library/Logs/Vesper.log
screencapture -x "$RUNNER_TEMP/app.png"
sed -n "/Call graph/,/Total number/p" "$RUNNER_TEMP/start.txt" | grep -A45 "main-thread" | cut -c1-170
kill %1
exit $code
