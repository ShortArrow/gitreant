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
  output="$(cd "$work" && bash "$here/check-acceptance-tests.sh" docs/ACCEPTANCE.md 2>&1)" || actual=$?
  if [ "$actual" -ne "$2" ]; then
    echo "FAIL: $1 (exit $actual, expected $2)"
    printf '%s\n' "$output"
    failures=$((failures + 1))
  elif [ -n "${3:-}" ] && ! printf '%s\n' "$output" | grep -Fq -- "$3"; then
    echo "FAIL: $1 (output lacks: $3)"
    printf '%s\n' "$output"
    failures=$((failures + 1))
  else
    echo "ok: $1"
  fi
}

named='| Run `tool doctor` | It says `[ok]` | `tests/doctor.rs::doctor_says_ok` |'
unnamed='| Click the row | The pane opens | no automated test |'

table "$named" "$unnamed"
tests '/// docs/ACCEPTANCE.md: Run `tool doctor`' '#[test]' 'fn doctor_says_ok() {}'
expect "a named row and a marked row pass" 0

table "$named" '| Click the row | The pane opens |'
expect "a row with neither a test nor the mark fails" 1 "Click the row"

table "$named" '| Click the row | The pane opens | later |'
expect "a row whose third cell is neither a test nor the mark fails" 1 "Click the row"

table "$named" "$unnamed"
tests '/// docs/ACCEPTANCE.md: Run `tool doctor`' '#[test]' 'fn doctor_says_fine() {}'
expect "a row naming a test that does not exist fails" 1 "doctor_says_ok"

table '| Run `tool doctor` | It says `[ok]` | `tests/absent.rs::doctor_says_ok` |'
tests '#[test]' 'fn doctor_says_ok() {}'
expect "a row naming a test in a file that does not exist fails" 1 "tests/absent.rs"

table '| Run `tool doctor` | It says `[ok]` | no automated test |'
tests '/// docs/ACCEPTANCE.md: Run `tool doctor`' '#[test]' 'fn doctor_says_ok() {}'
expect "a test naming a row that does not name it back fails" 1 "doctor_says_ok"

table "$unnamed"
tests '/// docs/ACCEPTANCE.md: Run `tool doctor`' '#[test]' 'fn doctor_says_ok() {}'
expect "a test naming a row the table does not have fails" 1 'Run `tool doctor`'

table "$named"
tests '/// docs/ACCEPTANCE.md: Run `tool doctor`' '/// more words' '#[test]' 'fn doctor_says_ok() {}' '' 'fn helper() {}'
expect "the test after a naming comment is the one it names, so the example passes" 0

if [ "$failures" -gt 0 ]; then
  echo "$failures example(s) failed"
  exit 1
fi
echo "all examples pass"
