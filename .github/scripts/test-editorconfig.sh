#!/usr/bin/env bash
# Behaviour examples for check-editorconfig.sh, run against a throwaway
# repository whose .editorconfig and files each example replaces.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
failures=0

git -C "$work" init -q
git -C "$work" config user.name test
git -C "$work" config user.email test@example.invalid
git -C "$work" config commit.gpgsign false
git -C "$work" config core.autocrlf false

config='root = true

[*]
charset = utf-8
end_of_line = lf
insert_final_newline = true
trim_trailing_whitespace = true
indent_style = space

[Makefile]
indent_style = tab

[*.lock]
trim_trailing_whitespace = unset

[gen/**]
charset = unset
end_of_line = unset
insert_final_newline = unset
trim_trailing_whitespace = unset
indent_style = unset

[*.{a,b}]
insert_final_newline = false'

# fresh: an index holding only .editorconfig ($config) and a conforming file.
fresh() {
  git -C "$work" rm -rqf --cached . >/dev/null 2>&1 || true
  find "$work" -mindepth 1 -maxdepth 1 ! -name .git -exec rm -rf {} +
  printf '%s\n' "$config" >"$work/.editorconfig"
  printf 'one\n  two\n' >"$work/plain.txt"
  git -C "$work" add .editorconfig plain.txt
}

# stage <path> <printf format>: write the file and add it to the index.
stage() {
  mkdir -p "$(dirname "$work/$1")"
  # shellcheck disable=SC2059
  printf "$2" >"$work/$1"
  git -C "$work" add "$1"
}

# expect <description> <expected exit code>: check the index.
expect() {
  local actual=0
  (cd "$work" && bash "$here/check-editorconfig.sh") >/dev/null 2>&1 || actual=$?
  if [ "$actual" -ne "$2" ]; then
    echo "FAIL: $1 (exit $actual, expected $2)"
    failures=$((failures + 1))
  else
    echo "ok: $1"
  fi
}

fresh
expect "files that follow the configuration pass" 0

fresh; stage a.txt 'one\r\ntwo\r\n'
expect "a CRLF line ending fails under end_of_line = lf" 1

fresh; stage a.txt 'one\ntwo'
expect "a missing final newline fails" 1

fresh; stage a.txt 'one \ntwo\n'
expect "a trailing space fails" 1

fresh; stage a.txt 'one\t\n'
expect "a trailing tab fails" 1

fresh; stage a.txt 'one\n\ttwo\n'
expect "a tab indent fails under indent_style = space" 1

fresh; stage Makefile 'all:\n\techo ok\n'
expect "a tab indent passes under indent_style = tab" 0

fresh; stage Makefile 'all:\n    echo ok\n'
expect "a space indent fails under indent_style = tab" 1

fresh; stage a.txt '\357\273\277one\n'
expect "a UTF-8 byte order mark fails under charset = utf-8" 1

fresh; stage a.txt 'caf\351\n'
expect "bytes that are not UTF-8 fail under charset = utf-8" 1

fresh; stage a.txt 'café\n'
expect "UTF-8 text passes" 0

fresh; stage deps.lock 'one \n'
expect "unset drops a property set by an earlier section" 0

fresh; stage deps.lock 'one\r\n'
expect "unset drops only the property it names" 1

fresh; stage gen/out.txt '\ttwo \r\nthree'
expect "a pattern with a slash covers the directory below the root" 0

fresh; stage sub/gen/out.txt 'one \n'
expect "a pattern with a slash does not match deeper down" 1

fresh; stage sub/x.a 'one'; stage x.b 'one'
expect "a brace pattern matches each alternative, at any depth" 0

fresh; stage x.c 'one'
expect "a brace pattern matches nothing else" 1

fresh; stage image.bin 'one \000 two'
expect "a file git treats as binary is skipped" 0

fresh; stage a.txt 'one\n'; printf 'one \r\n' >"$work/a.txt"
expect "the staged content is checked, not the working tree" 0

fresh; stage a.txt 'one\n'
printf '%s\n' "$config" '[a.txt]' 'end_of_line = crlf' >"$work/.editorconfig"
git -C "$work" add .editorconfig
expect "a value the check does not know fails rather than passing" 1

fresh; printf '%s\n' "$config" '[[ab].txt]' 'indent_style = tab' >"$work/.editorconfig"
git -C "$work" add .editorconfig
expect "a pattern the check does not know fails rather than passing" 1

if [ "$failures" -gt 0 ]; then
  echo "$failures example(s) failed"
  exit 1
fi
