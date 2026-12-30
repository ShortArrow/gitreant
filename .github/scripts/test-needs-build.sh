#!/usr/bin/env bash
# Behaviour examples for needs-build.sh: each gives the paths a change
# touches and the answer expected.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
failures=0

expect() {
  local name="$1" want="$2" paths="$3" got
  got="$(printf '%s' "$paths" | bash "$here/needs-build.sh")"
  if [ "$got" != "$want" ]; then
    echo "FAIL: $name (answered $got, expected $want)"
    failures=$((failures + 1))
  else
    echo "ok: $name"
  fi
}

expect "the README alone needs no build" false 'README.md
'
expect "documents in any directory need no build" false 'CHANGELOG.md
docs/FEATURES.md
docs/FEATURES.jp.md
docs/images/graph.png
'
expect "a source file needs the builds" true 'src/main.rs
'
expect "one source file among documents needs the builds" true 'README.md
frontend/src/App.tsx
docs/QUALITY.md
'
expect "a Markdown file of the frontend needs the builds" true 'frontend/README.md
'
expect "a decision record needs the builds: cargo test reads them" true 'docs/adr/README.md
'
expect "the workflow itself needs the builds" true '.github/workflows/ci.yml
'
expect "a file only named like the docs directory needs the builds" true 'docs.rs
'
expect "a file whose name only ends like Markdown needs the builds" true 'src/notes.md.rs
'
expect "a change that names no path needs the builds" true ''

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
git -C "$work" init -q
git -C "$work" config user.name test
git -C "$work" config user.email test@example.invalid
git -C "$work" config commit.gpgsign false
mkdir "$work/src" "$work/docs"
printf 'fn main() {}\n' >"$work/src/main.rs"
git -C "$work" add -A
git -C "$work" commit -q -m "a source file"
git -C "$work" mv src/main.rs docs/main.md
git -C "$work" commit -q -m "move it among the documents"
expect "a source file moved among the documents needs the builds" true \
  "$(git -C "$work" diff --no-renames --name-only HEAD~1 HEAD)
"

if [ "$failures" -ne 0 ]; then
  echo "$failures example(s) failed"
  exit 1
fi
