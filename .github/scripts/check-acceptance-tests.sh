#!/usr/bin/env bash
# Fail when an acceptance table has a row with neither a named test nor the
# mark, names a test that does not exist, or disagrees with a test's naming
# comment. A named test has the form `tests/file.rs::test_name` in the table.
# A test names its row with `/// docs/ACCEPTANCE.md: the row's Do text`.
#
# Usage: check-acceptance-tests.sh [table...]
#   table  an acceptance table; without arguments, the tables are
#          docs/ACCEPTANCE.md and docs/ACCEPTANCE.jp.md. Run from the
#          repository's root.
set -euo pipefail
export LC_ALL=C

marks=("no automated test" "未作成")
if [ "$#" -gt 0 ]; then
  tables=("$@")
else
  tables=(docs/ACCEPTANCE.md docs/ACCEPTANCE.jp.md)
fi
problems=0

problem() {
  echo "FAIL: $1"
  problems=$((problems + 1))
}

trimmed() {
  local text="$1"
  text="${text#"${text%%[![:space:]]*}"}"
  text="${text%"${text##*[![:space:]]}"}"
  printf '%s' "$text"
}

# rows <table>: each body row as `line<TAB>do<TAB>third cell`, the third
# cell empty when the row has two.
rows() {
  awk -F'|' '
    /^\|/ {
      if ($2 ~ /^-+$/) { held = ""; next }
      if (held != "") print held
      held = NR "\t" $2 "\t" (NF >= 5 ? $4 : "")
      next
    }
    { if (held != "") print held; held = "" }
    END { if (held != "") print held }
  ' "$1" | tr -d '\r'
}

is_mark() {
  local mark
  for mark in "${marks[@]}"; do
    [ "$1" = "$mark" ] && return 0
  done
  return 1
}

has_test() {
  [ -f "$1" ] && grep -Eq "^[[:space:]]*(pub )?(async )?fn $2\(" "$1"
}

for table in "${tables[@]}"; do
  while IFS=$'\t' read -r line action cell; do
    action="$(trimmed "$action")"
    cell="$(trimmed "$cell")"
    if is_mark "$cell"; then
      continue
    fi
    case "$cell" in
      '`'*'::'*'`')
        named="${cell#\`}"
        named="${named%\`}"
        if ! has_test "${named%%::*}" "${named##*::}"; then
          problem "$table:$line names $named, which does not exist"
        fi
        ;;
      *)
        problem "$table:$line has neither a test nor the mark: $action"
        ;;
    esac
  done < <(rows "$table")
done

while IFS=$'\t' read -r file table action name; do
  wanted="\`$file::$name\`"
  found=0
  if [ -f "$table" ]; then
    while IFS=$'\t' read -r _ row_action cell; do
      if [ "$(trimmed "$row_action")" = "$action" ] && [ "$(trimmed "$cell")" = "$wanted" ]; then
        found=1
      fi
    done < <(rows "$table")
  fi
  if [ "$found" -eq 0 ]; then
    problem "$file: $name names the row \"$action\" of $table, which does not name it back"
  fi
done < <(
  for file in tests/*.rs; do
    [ -f "$file" ] || continue
    awk -v file="$file" '
      { sub(/\r$/, "") }
      match($0, /^[[:space:]]*\/\/\/ [^ ]+\.md: /) {
        rest = $0
        sub(/^[[:space:]]*\/\/\/ /, "", rest)
        split_at = index(rest, ": ")
        table = substr(rest, 1, split_at - 1)
        action = substr(rest, split_at + 2)
        waiting = 1
        next
      }
      waiting && match($0, /fn [A-Za-z0-9_]+\(/) {
        name = substr($0, RSTART + 3, RLENGTH - 4)
        print file "\t" table "\t" action "\t" name
        waiting = 0
      }
    ' "$file"
  done
)

if [ "$problems" -gt 0 ]; then
  echo "$problems row(s) and test(s) do not agree"
  exit 1
fi
echo "every acceptance row names a test that names it back, or carries the mark"
