#!/bin/bash
# Compare hslint-rs with reference HLint on a directory: cmpdir.sh DIR NAME [extra args]
#
# Environment variables:
#   REF      the reference HLint binary (default: the HLint 3.10 fork build)
#   NEWARGS  extra arguments for hslint-rs only, such as --ghc-version=9.14
#   TAG      a prefix for the cached outputs in /tmp/cmp, one for each REF
REF=${REF:-/nix/store/2fr9ma87vhdvynsv9l162dbc4qv3dryl-hlint-3.10/bin/.hlint-wrapped}
NEW=~/Developer/hslint-rs/target/release/hslint-rs
DIR=$1; NAME=${TAG:+$TAG.}$2; shift 2
mkdir -p /tmp/cmp
if [ ! -f /tmp/cmp/$NAME.ref.json ]; then
  /usr/bin/time -p $REF "$DIR" --json -j10 "$@" > /tmp/cmp/$NAME.ref.json 2> /tmp/cmp/$NAME.ref.err
  grep -E "^real" /tmp/cmp/$NAME.ref.err | sed 's/^/ref /'
fi
/usr/bin/time -p $NEW "$DIR" --json -j10 $NEWARGS "$@" > /tmp/cmp/$NAME.new.json 2> /tmp/cmp/$NAME.new.err
grep -E "^real" /tmp/cmp/$NAME.new.err | sed 's/^/new /'
if cmp -s /tmp/cmp/$NAME.ref.json /tmp/cmp/$NAME.new.json; then echo "$NAME: IDENTICAL"; else
  python3 ~/Developer/hslint-rs/scripts/compare.py /tmp/cmp/$NAME.ref.json /tmp/cmp/$NAME.new.json | head -30
fi
