#!/usr/bin/env bash
# Behaviour examples for check-rust-version.sh, run against package lists
# each example writes in the shape `cargo metadata` prints.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
failures=0

# packages <declared or "null"> <name=version or name=null>...: the list of a
# root package declaring that version and of the dependencies named.
packages() {
  local declared="$1"
  shift
  {
    printf '{"resolve":{"root":"root"},"packages":['
    printf '{"id":"root","name":"root","rust_version":%s}' "$declared"
    for dep in "$@"; do
      printf ',{"id":"%s","name":"%s","rust_version":%s}' \
        "${dep%%=*}" "${dep%%=*}" "${dep#*=}"
    done
    printf ']}\n'
  } >"$work/metadata.json"
}

# expect <description> <expected exit code>: check the list last written.
expect() {
  local actual=0
  bash "$here/check-rust-version.sh" "$work/metadata.json" >/dev/null 2>&1 || actual=$?
  if [ "$actual" -ne "$2" ]; then
    echo "FAIL: $1 (exit $actual, expected $2)"
    failures=$((failures + 1))
  else
    echo "ok: $1"
  fi
}

packages '"1.95"' 'a="1.95"' 'b="1.70.0"' 'c=null'
expect "the version the highest dependency needs passes" 0

packages '"1.96"' 'a="1.95"'
expect "a higher version than any dependency needs passes" 0

packages '"1.94"' 'a="1.95"' 'b="1.70"'
expect "a lower version than a dependency needs fails" 1

packages '"1.95"' 'a="1.95.1"'
expect "a dependency needing a later patch release fails" 1

packages '"1.9"' 'a="1.10"'
expect "versions compare as numbers, not as text" 1

packages 'null' 'a="1.95"'
expect "a package that declares no version fails" 1

packages '"1.95"' 'a=null'
expect "dependencies that declare nothing pass" 0

printf '{"resolve":{"root":null},"packages":[{"id":"a","name":"a","rust_version":"1.95"}]}\n' \
  >"$work/metadata.json"
expect "a list without a root package fails rather than passing" 1

if [ "$failures" -gt 0 ]; then
  echo "$failures example(s) failed"
  exit 1
fi
