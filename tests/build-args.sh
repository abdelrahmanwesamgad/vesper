#!/bin/sh
# build.sh does nothing at all with an argument it does not know. It runs as a copy in an empty folder: had it gone on, there would be nothing to build or install.
D=$(mktemp -d); trap 'rm -rf "$D"' EXIT
cp "$(dirname "$0")/../build.sh" "$D/"
try() { # <exit code> <arguments...>
  want=$1; shift
  out=$(PATH=/bin:/usr/bin sh "$D/build.sh" "$@" 2>&1); code=$?
  [ $code = "$want" ] && [ "$out" = "usage: ./build.sh [--no-install | --install | --trial]" ] && [ "$(ls "$D")" = build.sh ] || { echo "WRONG build.sh $*: exit $code, $out"; exit 1; }
}
try 0 --help; try 2 -h; try 2 --no-instal; try 2 ""; try 2 --no-install --trial; try 2 --install x
echo "build.sh arguments: ok"
