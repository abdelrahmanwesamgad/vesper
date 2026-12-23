#!/bin/bash
# When the automatic update may build a new version, tried on small local repositories. Changes nothing outside a temporary folder.
cd "$(dirname "$0")" || exit 1
D=$(mktemp -d); bad=0
sed -n '/^let updateScript = """/,/^"""/p' ../Vesper.swift | sed '1d;$d' > "$D/update"
g() { git -C "$D/repo" -c user.name=t -c user.email=t@t "$@"; }
check() { # check <name> <exit code> <version> <version that did not build>
  sh "$D/update" "$D/repo" "$3" "$D/work" "$4" "$5" >/dev/null 2>&1; code=$?
  [ $code = "$2" ] && echo "ok    $1" || { echo "WRONG $1: $code, not $2"; bad=1; }
}
git init -q -b main "$D/repo"; printf 'exit 0\n' > "$D/repo/build.sh"; chmod +x "$D/repo/build.sh"; g add .; g commit -qm old; old=$(g rev-parse HEAD)
g checkout -q -b own; g commit -q --allow-empty -m own; own=$(g rev-parse HEAD); g checkout -q main
g commit -q --allow-empty -m new; new=$(g rev-parse HEAD)
check "a newer version is built" 0 "$old" "" asked
check "the same version" 11 "$new" "" asked
check "a build with own commits is left alone" 14 "$own" "" asked
check "a version that did not build is not tried again" 12 "$old" "$new"
printf 'exit 1\n' > "$D/repo/build.sh"; g commit -qam broken
check "a broken version" 1 "$old" "" asked
mv "$D/repo" "$D/gone"; check "no connection" 10 "$old" "" asked
exit $bad
