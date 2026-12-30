#!/usr/bin/env bash
# Answer whether a change needs the jobs that build and test the program.
#
# Usage: git diff --no-renames --name-only BASE HEAD | needs-build.sh
#
# Without --no-renames a file moved out of the source into docs/ is listed
# under its new path alone and would pass for a document.
#
# Reads the paths a change touches, one a line, and prints `false` when
# every one is a document: a Markdown file or a file under docs/, outside
# frontend/ and docs/adr/. No build, test or package reads those; the
# decision records are read by `cargo test` (tests/docs.rs). Prints `true`
# otherwise, and for a change that names no path, so that an answer that
# cannot be worked out runs the builds.
set -euo pipefail
export LC_ALL=C

seen=0
while IFS= read -r path; do
  [ -n "$path" ] || continue
  seen=1
  case "$path" in
    frontend/* | docs/adr/*) echo true; exit 0 ;;
    docs/* | *.md) ;;
    *) echo true; exit 0 ;;
  esac
done

if [ "$seen" -eq 1 ]; then
  echo false
else
  echo true
fi
