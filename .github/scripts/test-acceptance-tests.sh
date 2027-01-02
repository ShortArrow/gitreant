#!/usr/bin/env bash
# Behaviour examples for check-acceptance-tests.sh, each writing an acceptance
# table and a test file before checking the result.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
failures=0

# table <row>...: write the table from the rows given, under its header.
table() {
  mkdir -p "$work/docs"
  {
    printf '%s\n' '# Manual acceptance' '' '| Do | Passes when | Automated test |' '|---|---|---|'
    printf '%s\n' "$@"
  } >"$work/docs/ACCEPTANCE.md"
}

# tests <line>...: write tests/doctor.rs from the lines given.
tests() {
  mkdir -p "$work/tests"
  printf '%s\n' "$@" >"$work/tests/doctor.rs"
}

# expect <description> <expected exit code> [text the output must hold]
expect() {
  local actual=0 output
  local tables=(docs/ACCEPTANCE.md)
  [ -n "${both:-}" ] && tables+=(docs/ACCEPTANCE.jp.md)
  output="$(cd "$work" && bash "$here/check-acceptance-tests.sh" "${tables[@]}" 2>&1)" || actual=$?
  if [ "$actual" -ne "$2" ]; then
    echo "FAIL: $1 (exit $actual, expected $2)"
    printf '%s\n' "$output"
    failures=$((failures + 1))
  elif [ -n "${3:-}" ] && ! printf '%s\n' "$output" | grep -F${whole:+x}q -- "$3"; then
    echo "FAIL: $1 (output lacks: $3)"
    printf '%s\n' "$output"
    failures=$((failures + 1))
  else
    echo "ok: $1"
  fi
}

# second <row>...: write the second-language table from the rows given.
second() {
  {
    printf '%s\n' '# 手動の受け入れ確認' '' '| 操作 | 合格の基準 | 自動テスト |' '|---|---|---|'
    printf '%s\n' "$@"
  } >"$work/docs/ACCEPTANCE.jp.md"
}

# expect_both: as expect, with both tables given to the check.
expect_both() {
  both=1 expect "$@"
}

# expect_line: as expect, the text being one whole line of the output.
expect_line() {
  whole=1 expect "$@"
}

named_jp='| `tool doctor` を実行する | `[ok]` と表示される | `tests/doctor.rs::doctor_says_ok` |'
named='| Run `tool doctor` | It says `[ok]` | `tests/doctor.rs::doctor_says_ok` |'
unnamed='| Click the row | The pane opens | no test named |'

table "$named" "$unnamed"
tests '/// docs/ACCEPTANCE.md: Run `tool doctor`' '#[test]' 'fn doctor_says_ok() {}'
expect "a named row and a marked row pass" 0

table "$named" '| Click the row | The pane opens |'
expect_line "a row with neither a test nor the mark fails" 1 \
  "FAIL: docs/ACCEPTANCE.md:6 has neither a test nor the mark: Click the row"

table "$named" '| Click the row | The pane opens | later |'
expect_line "a row whose third cell is neither a test nor the mark fails" 1 \
  "FAIL: docs/ACCEPTANCE.md:6 has neither a test nor the mark: Click the row"

table "$named" "$unnamed"
tests '/// docs/ACCEPTANCE.md: Run `tool doctor`' '#[test]' 'fn doctor_says_fine() {}'
expect_line "a row naming a test that does not exist fails" 1 \
  "FAIL: docs/ACCEPTANCE.md:5 names tests/doctor.rs::doctor_says_ok, which does not exist"

table '| Run `tool doctor` | It says `[ok]` | `tests/absent.rs::doctor_says_ok` |'
tests '#[test]' 'fn doctor_says_ok() {}'
expect_line "a row naming a test in a file that does not exist fails" 1 \
  "FAIL: docs/ACCEPTANCE.md:5 names tests/absent.rs::doctor_says_ok, which does not exist"

table '| Run `tool doctor` | It says `[ok]` | no test named |'
tests '/// docs/ACCEPTANCE.md: Run `tool doctor`' '#[test]' 'fn doctor_says_ok() {}'
expect_line "a test naming a row that does not name it back fails" 1 \
  'FAIL: tests/doctor.rs: doctor_says_ok names the row "Run `tool doctor`" of docs/ACCEPTANCE.md, which does not name it back'

table "$unnamed"
tests '/// docs/ACCEPTANCE.md: Run `tool doctor`' '#[test]' 'fn doctor_says_ok() {}'
expect_line "a test naming a row the table does not have fails" 1 \
  'FAIL: tests/doctor.rs: doctor_says_ok names the row "Run `tool doctor`" of docs/ACCEPTANCE.md, which does not name it back'

table "$named"
tests '/// docs/ACCEPTANCE.md: Run `tool doctor`' '/// more words' '#[test]' 'fn doctor_says_ok() {}' '' 'fn helper() {}'
expect "the test after a naming comment is the one it names, so the example passes" 0

table "$named"
tests '#[test]' 'fn doctor_says_ok() {}'
expect_line "a row naming a test whose doc comment does not name it fails" 1 \
  "FAIL: docs/ACCEPTANCE.md:5 names tests/doctor.rs::doctor_says_ok, whose doc comment does not name the row"

table "$named"
tests '/// docs/ACCEPTANCE.md: Run `tool doctor`' '#[test]' 'fn doctor_says_ok() {}'
rm "$work/docs/ACCEPTANCE.md"
expect_line "a table file that does not exist fails" 1 \
  "FAIL: docs/ACCEPTANCE.md does not exist"

table "$named"
tests '/// docs/ACCEPTANCE.md: Run `tool doctor`' '#[test]' 'fn doctor_says_ok() {}' '/// docs/ACCEPTANCE.md: Run `tool doctor`'
expect_line "a naming comment with no test function after it fails" 1 \
  'FAIL: tests/doctor.rs names the row "Run `tool doctor`" of docs/ACCEPTANCE.md, and no test follows the comment'

table "$named" '| Run `tool list` | It lists | `tests/doctor.rs::doctor_says_ok` |'
tests '/// docs/ACCEPTANCE.md: Run `tool doctor`' '/// docs/ACCEPTANCE.md: Run `tool list`' '#[test]' 'fn doctor_says_ok() {}'
expect "PLACEHOLDER one test names two rows" 0

table "$named" "$unnamed"
tests '/// docs/ACCEPTANCE.md: Run `tool doctor`' '/// see fn helper() for the port' '#[test]' 'fn doctor_says_ok() {}'
expect "a comment mentioning fn between a naming comment and the test is ignored, so the example passes" 0

table "$named" "$unnamed"
tests '/// docs/ACCEPTANCE.md: Run `tool doctor`' '#[test]' 'fn doctor_says_ok() {}'
second "$named_jp" '| 行をクリックする | ペインが開く | テスト名なし |'
expect_both "a second table that agrees with the first row for row passes" 0

second '| `tool doctor` を実行する | `[ok]` と表示される | テスト名なし |' '| 行をクリックする | ペインが開く | テスト名なし |'
expect_both "PLACEHOLDER second table marks a row the first names" 1 "docs/ACCEPTANCE.jp.md"

table
tests '#[test]' 'fn doctor_says_ok() {}'
expect_line "an acceptance table with its title, header and separator but no rows fails" 1 \
  "FAIL: docs/ACCEPTANCE.md has no rows"

table "$named" ' | Click the row | The pane opens |'
tests '/// docs/ACCEPTANCE.md: Run `tool doctor`' '#[test]' 'fn doctor_says_ok() {}'
expect_line "a space-indented row with neither a test nor the mark fails" 1 \
  "FAIL: docs/ACCEPTANCE.md:6 has neither a test nor the mark: Click the row"

table "$named" "$(printf '\t| Click the row | The pane opens |')"
expect_line "a tab-indented row with neither a test nor the mark fails" 1 \
  "FAIL: docs/ACCEPTANCE.md:6 has neither a test nor the mark: Click the row"

table "$named"
second "$named_jp" '| `tool doctor` を実行する | 別の結果になる | テスト名なし |'
expect_both "a second table with a marked row whose Do text matches a row naming a test fails" 1 \
  'FAIL: docs/ACCEPTANCE.jp.md:5 names a test, and another row has the same text: `tool doctor` を実行する'

table "$named" '| Run `tool doctor` | It says more | no test named |'
expect_line "a first table with a marked row whose Do text matches a row naming a test fails" 1 \
  'FAIL: docs/ACCEPTANCE.md:5 names a test, and another row has the same text: Run `tool doctor`'

if [ "$failures" -gt 0 ]; then
  echo "$failures example(s) failed"
  exit 1
fi
echo "all examples pass"
