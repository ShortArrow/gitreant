#!/usr/bin/env bash
# Answer whether a change needs the jobs that build and test the program.
#
# Usage: git diff --no-renames --name-only BASE HEAD | needs-build.sh
#
# Without --no-renames a file moved out of the source into docs/ is listed
# under its new path alone and would pass for a document.
#
# Reads the paths a change touches, one a line, and prints `false` when
# every one is a document:
#   README.md, CHANGELOG.md and .github/SECURITY.md;
#   a Markdown file directly in docs/;
#   an image directly in docs/images/.
# No job of the workflow builds, tests or packages from those. The decision
# records in docs/adr/ are not among them: `cargo test` reads them (tests/docs.rs). Prints
# `true` otherwise, and for a change that names no path, so that an answer
# that cannot be worked out runs the builds.
set -euo pipefail
export LC_ALL=C

is_document() {
  local path="$1" name
  case "$path" in
    README.md | CHANGELOG.md | .github/SECURITY.md) return 0 ;;
    docs/images/*)
      name="${path#docs/images/}"
      case "$name" in
        */*) return 1 ;;
        *.png | *.svg | *.jpg | *.jpeg | *.gif | *.webp) return 0 ;;
      esac
      return 1
      ;;
    docs/*)
      name="${path#docs/}"
      case "$name" in
        */*) return 1 ;;
        *.md) return 0 ;;
      esac
      return 1
      ;;
  esac
  return 1
}

seen=0
while IFS= read -r path || [ -n "$path" ]; do
  [ -n "$path" ] || continue
  seen=1
  if ! is_document "$path"; then
    echo true
    exit 0
  fi
done

if [ "$seen" -eq 1 ]; then
  echo false
else
  echo true
fi
