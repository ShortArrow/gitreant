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

document() {
  expect "$1 alone needs no build" false "$1
"
}

not_a_document() {
  expect "$1 needs the builds: $2" true "$1
"
}

document README.md
document CHANGELOG.md
document .github/SECURITY.md
document docs/FEATURES.md
document docs/FEATURES.jp.md
document docs/images/screenshot-dark.png
document docs/images/logo.svg

expect "documents together need no build" false 'README.md
docs/README.jp.md
docs/images/screenshot-light.png
'
expect "one source file among documents needs the builds" true 'README.md
frontend/src/App.tsx
docs/QUALITY.md
'
expect "a change that names no path needs the builds" true ''
expect "a last path without its line end is still read" true 'README.md
src/main.rs'

not_a_document src/main.rs "a source file"
not_a_document docs/adr/README.md "cargo test reads the decision records"
not_a_document docs/adr/0001-first.jp.md "cargo test reads the decision records"
not_a_document .github/workflows/ci.yml "the workflow itself"
not_a_document src/help.md "Markdown the program could embed"
not_a_document tests/fixtures/sample.md "Markdown a test could read"
not_a_document packaging/apt/README.md "Markdown a package could carry"
not_a_document frontend/README.md "Markdown of the frontend"
not_a_document docs/build.rs "a program kept in docs/"
not_a_document docs/images/draw.py "a program kept among the images"
not_a_document docs/guide/intro.md "a directory of docs/ nothing vouches for"
not_a_document docs/images/raw/shot.png "a directory of the images nothing vouches for"
not_a_document sub/README.md "a README that is not the root one"
not_a_document docs.rs "a file only named like the docs directory"
not_a_document docs/notes.md.rs "a name that only holds .md"
not_a_document LICENSE-MIT "a file the package carries"

# A file moved from the source into docs/: two trees, no commit.
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
git -C "$work" init -q
mkdir "$work/src" "$work/docs"
printf 'fn main() {}\n' >"$work/src/main.rs"
git -C "$work" add -A
before="$(git -C "$work" write-tree)"
git -C "$work" mv src/main.rs docs/main.md
after="$(git -C "$work" write-tree)"
expect "a source file moved among the documents needs the builds" true \
  "$(git -C "$work" diff --no-renames --name-only "$before" "$after")
"

# The workflow must list paths the same way, or the example above pins
# only this file.
if grep -q -- 'git diff --no-renames --name-only "$BASE" "$GITHUB_SHA"' \
  "$here/../workflows/ci.yml"; then
  echo "ok: the workflow lists both paths of a moved file"
else
  echo "FAIL: the workflow does not list paths with --no-renames"
  failures=$((failures + 1))
fi

if [ "$failures" -ne 0 ]; then
  echo "$failures example(s) failed"
  exit 1
fi
