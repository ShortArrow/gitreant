#!/usr/bin/env bash
# Behaviour examples for check-breaks.sh, run in a throwaway repository with
# a stand-in for cargo: its test `holds` passes while code.txt has the line
# `left good right good`, and its test `blind` always passes.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
failures=0

cat >"$work/cargo" <<'EOF'
#!/usr/bin/env bash
cat code.txt >>seen.txt
if grep -Fxq "left good right good" code.txt; then
  echo "test tests::holds ... ok"
else
  echo "test tests::holds ... FAILED"
fi
echo "test blind ... ok"
EOF
chmod +x "$work/cargo"

mkdir "$work/repo"
cd "$work/repo"
git init -q
git config user.name T
git config user.email t@example.com
git config commit.gpgsign false
git config core.autocrlf false
printf 'left good right good\n' >code.txt
git add code.txt
git commit -q -m code

# record <line>...: write the break list from the lines given.
record() {
  printf '%s\n' "$@" >"$work/list.txt"
}

# expect <description> <expected exit code> [text the output must hold]
expect() {
  local actual=0
  : >seen.txt
  CARGO="$work/cargo" bash "$here/check-breaks.sh" "$work/list.txt" >"$work/out" 2>&1 || actual=$?
  if [ "$actual" -ne "$2" ]; then
    echo "FAIL: $1 (exit $actual, expected $2)"
    failures=$((failures + 1))
  elif [ -n "${3:-}" ] && ! grep -Fq "$3" "$work/out"; then
    echo "FAIL: $1 (the output lacks: $3)"
    failures=$((failures + 1))
  elif [ "$(cat code.txt)" != "$code" ]; then
    echo "FAIL: $1 (code.txt was left as: $(cat code.txt))"
    failures=$((failures + 1))
  else
    echo "ok: $1"
  fi
}

# saw <description> <content>: the stand-in ran on that content.
saw() {
  if grep -Fxq "$2" seen.txt; then
    echo "ok: $1"
  else
    echo "FAIL: $1 (never ran on: $2)"
    failures=$((failures + 1))
  fi
}

code="left good right good"

record "break: left" "file: code.txt" "find: left good" "with: left bad" "run: --lib" "test: holds"
expect "a break its test catches passes" 0 "caught: left (holds)"
saw "the test ran on the broken file" "left bad right good"

record "break: left" "file: code.txt" "find: left good" "with: left bad" "run: --lib" "test: blind"
expect "a break its test lets through fails" 1 "NOT CAUGHT: left (blind still passes)"

record "# a comment" "break: gone" "file: code.txt" "find: left " "with:" "run: --lib" "test: holds"
expect "an empty replacement removes the text" 0 "caught: gone"
saw "the text was removed" "good right good"

record "break: absent" "file: code.txt" "find: middle" "with: x" "run: --lib" "test: holds"
expect "text that is not in the file fails" 1 "occurs 0 times"

record "break: twice" "file: code.txt" "find: good" "with: bad" "run: --lib" "test: holds"
expect "text found twice without saying which fails" 1 "occurs 2 times"

record "break: second" "file: code.txt" "find: good" "with: bad" "nth: 2 of 2" "run: --lib" "test: holds"
expect "the second of two is the one replaced" 0 "caught: second"
saw "only the second was replaced" "left good right bad"

record "break: unknown" "file: code.txt" "find: left" "with: x" "run: --lib" "test: missing"
expect "a test that does not pass unbroken fails" 1 "missing does not pass unbroken"

record "break: one" "file: code.txt" "find: left good" "with: left bad" "run: --lib" "test: holds" \
  "" "break: two" "file: code.txt" "find: right good" "with: right bad" "run: --lib" "test: blind"
expect "one uncaught break among several fails" 1 "1 of 2 breaks are not shown to be caught"

record "break: half" "file: code.txt" "find: left"
expect "a record without its test is refused" 2 "incomplete record"

printf 'left good right good\nmore\n' >code.txt
code="$(cat code.txt)"
record "break: left" "file: code.txt" "find: left good" "with: left bad" "run: --lib" "test: holds"
expect "a file with uncommitted changes is not edited" 1 "has uncommitted changes"

if [ "$failures" -gt 0 ]; then
  echo "$failures example(s) failed"
  exit 1
fi
echo "all examples passed"
