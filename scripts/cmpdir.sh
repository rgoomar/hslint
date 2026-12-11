#!/bin/bash
# Compare hslint with reference HLint on a directory: cmpdir.sh DIR NAME [extra args]
#
# Environment variables:
#   REF      the reference HLint binary (default: `hlint` on PATH)
#   NEWARGS  extra arguments for hslint only, such as --ghc-version=9.14
#   TAG      a prefix for the cached outputs in /tmp/cmp, one for each REF
REF=${REF:-hlint}
if ! command -v "$REF" >/dev/null 2>&1; then
  echo "error: reference HLint binary '$REF' not found (install hlint or set REF=/path/to/hlint)" >&2
  exit 1
fi
ROOT=$(cd "$(dirname "$0")/.." && pwd)
NEW=$ROOT/target/release/hslint
DIR=$1; NAME=${TAG:+$TAG.}$2; shift 2
mkdir -p /tmp/cmp
if [ ! -f /tmp/cmp/$NAME.ref.json ]; then
  /usr/bin/time -p $REF "$DIR" --json -j10 "$@" > /tmp/cmp/$NAME.ref.json 2> /tmp/cmp/$NAME.ref.err
  grep -E "^real" /tmp/cmp/$NAME.ref.err | sed 's/^/ref /'
fi
/usr/bin/time -p $NEW "$DIR" --json -j10 $NEWARGS "$@" > /tmp/cmp/$NAME.new.json 2> /tmp/cmp/$NAME.new.err
grep -E "^real" /tmp/cmp/$NAME.new.err | sed 's/^/new /'
if cmp -s /tmp/cmp/$NAME.ref.json /tmp/cmp/$NAME.new.json; then echo "$NAME: IDENTICAL"; else
  python3 "$ROOT/scripts/compare.py" /tmp/cmp/$NAME.ref.json /tmp/cmp/$NAME.new.json | head -30
fi
