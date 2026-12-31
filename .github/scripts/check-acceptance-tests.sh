#!/usr/bin/env bash
# Fail when an acceptance table does not exist or has no rows; when a row
# has neither a named test nor the mark; when a named test does not exist;
# when a row of the first table names a test with no doc-comment line
# naming that row; when a later table does not have, on each row, the same
# named test as the first, or a mark if the first has a mark; either mark
# text counts; when a row names a test while another row of the same file
# has the same Do text; or when a naming comment names a row that does not
# name the test back or has no test function after it. In a table, a named
# test has the form `tests/file.rs::test_name`, and a row without one
# carries `no automated test` or `未作成`. A test in tests/*.rs names a row
# with `/// docs/ACCEPTANCE.md: the row's Do text`, and one test may name
# several rows with several naming comments.
#
# Usage: check-acceptance-tests.sh [table...]
#   table  acceptance tables; the first is the one the others are compared
#          with. Without arguments, the tables are docs/ACCEPTANCE.md and
#          docs/ACCEPTANCE.jp.md. Run from the repository's root.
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
    { sub(/^[[:space:]]+\|/, "|") }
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

# same_text_rows <rows file> <do text>: how many rows have that Do text.
same_text_rows() {
  wanted_text="$2" awk -F'\t' '
    { text = $2; gsub(/^[ \t]+|[ \t]+$/, "", text); if (text == ENVIRON["wanted_text"]) count++ }
    END { print count + 0 }
  ' "$1"
}

has_test() {
  [ -f "$1" ] && grep -Eq "^[[:space:]]*(pub )?(async )?fn $2\(" "$1"
}

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# Every naming comment of tests/*.rs as `file<TAB>table<TAB>do<TAB>test`,
# the test empty when no function follows the comment.
for file in tests/*.rs; do
  [ -f "$file" ] || continue
  awk -v file="$file" '
    function flush(name,    i) {
      for (i = 1; i <= held; i++) print file "\t" tables[i] "\t" actions[i] "\t" name
      held = 0
    }
    { sub(/\r$/, "") }
    /^[[:space:]]*\/\/\/ [^ ]+\.md: / {
      rest = $0
      sub(/^[[:space:]]*\/\/\/ /, "", rest)
      at = index(rest, ": ")
      held++
      tables[held] = substr(rest, 1, at - 1)
      actions[held] = substr(rest, at + 2)
      next
    }
    /^[[:space:]]*\/\// { next }
    held && match($0, /fn [A-Za-z0-9_]+\(/) { flush(substr($0, RSTART + 3, RLENGTH - 4)) }
    END { flush("") }
  ' "$file"
done >"$work/comments"

for table in "${tables[@]}"; do
  if [ ! -f "$table" ]; then
    problem "$table does not exist"
    continue
  fi
  rows "$table" >"$work/rows"
  if [ ! -s "$work/rows" ]; then
    problem "$table has no rows"
    continue
  fi
  while IFS=$'\t' read -r line action cell; do
    action="$(trimmed "$action")"
    cell="$(trimmed "$cell")"
    if is_mark "$cell"; then
      echo "-"
      continue
    fi
    case "$cell" in
      '`'*'::'*'`')
        named="${cell#\`}"
        named="${named%\`}"
        echo "$named"
        if ! has_test "${named%%::*}" "${named##*::}"; then
          problem "$table:$line names $named, which does not exist" >&2
        elif [ "$table" = "${tables[0]}" ] \
          && ! grep -Fxq "${named%%::*}"$'\t'"$table"$'\t'"$action"$'\t'"${named##*::}" "$work/comments"; then
          problem "$table:$line names $named, whose doc comment does not name the row" >&2
        fi
        if [ "$(same_text_rows "$work/rows" "$action")" -gt 1 ]; then
          problem "$table:$line names a test, and another row has the same text: $action" >&2
        fi
        ;;
      *)
        echo "?"
        problem "$table:$line has neither a test nor the mark: $action" >&2
        ;;
    esac
  done <"$work/rows" >"$work/named" 2>"$work/found"
  cat "$work/found"
  if [ "$table" = "${tables[0]}" ]; then
    cp "$work/named" "$work/first"
  elif ! cmp -s "$work/first" "$work/named"; then
    problem "$table does not name the same tests, row for row, as ${tables[0]}"
  fi
done

while IFS=$'\t' read -r file table action name; do
  if [ -z "$name" ]; then
    problem "$file names the row \"$action\" of $table, and no test follows the comment"
    continue
  fi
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
done <"$work/comments"

if [ "$problems" -gt 0 ]; then
  echo "$problems row(s) and test(s) do not agree"
  exit 1
fi
echo "every row either names an existing test or carries the mark, the first table's named tests name their rows back, every later table matches the first row for row on named tests and marks, and every naming comment precedes a test that its row names back"
