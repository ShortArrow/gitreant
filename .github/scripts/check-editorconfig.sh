#!/usr/bin/env bash
# Fail when a file in the index breaks a property its .editorconfig sections
# give it: charset = utf-8 (valid UTF-8, no byte order mark), end_of_line =
# lf, insert_final_newline = true, trim_trailing_whitespace = true and
# indent_style = space or tab (no line starts with the other). The staged
# content is read, so the working tree's line endings (core.autocrlf) do not
# count, and a file git treats as binary is skipped. indent_size is not
# checked: comment continuations and string literals indent by any amount.
# Only the root .editorconfig is read. A pattern or a value outside what is
# listed here fails the check instead of matching nothing.
set -euo pipefail

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

git show :.editorconfig >"$work/editorconfig"
git -c core.quotePath=false ls-files --eol | while IFS=$'\t' read -r info path; do
  case "$info" in
    i/-text*) ;;
    *) printf '%s\n' "$path" ;;
  esac
done >"$work/paths"

# Each path with the properties its sections leave it, as
# "path<TAB>key=value;key=value;".
awk -v errors="$work/awk-errors" '
function fail(message) {
  print message >errors
  bad = 1
}
function pattern(glob,    re, i, c, braces, anchored) {
  anchored = index(glob, "/") > 0
  sub(/^\//, "", glob)
  if (glob ~ /[\[\]]/ || glob ~ /\.\./) fail("unsupported pattern [" glob "]")
  re = ""
  braces = 0
  for (i = 1; i <= length(glob); i++) {
    c = substr(glob, i, 1)
    if (c == "*" && substr(glob, i + 1, 1) == "*") { re = re ".*"; i++ }
    else if (c == "*") re = re "[^/]*"
    else if (c == "?") re = re "[^/]"
    else if (c == "{") { if (braces) fail("unsupported pattern [" glob "]"); braces = 1; re = re "(" }
    else if (c == "}" && braces) { braces = 0; re = re ")" }
    else if (c == "," && braces) re = re "|"
    else if (c ~ /[.+()|^$\\]/) re = re "\\" c
    else re = re c
  }
  if (braces) fail("unsupported pattern [" glob "]")
  return anchored ? "^" re "$" : "^(.*/)?" re "$"
}
function known(key, value) {
  if (value == "unset") return 1
  if (key == "charset") return value == "utf-8"
  if (key == "end_of_line") return value == "lf"
  if (key == "insert_final_newline" || key == "trim_trailing_whitespace") return value == "true" || value == "false"
  if (key == "indent_style") return value == "space" || value == "tab"
  return 1
}
FNR == NR {
  line = $0
  sub(/\r$/, "", line)
  sub(/^[ \t]+/, "", line)
  sub(/[ \t]+$/, "", line)
  if (line == "" || line ~ /^[#;]/) next
  if (line ~ /^\[.*\]$/) {
    sections++
    regex[sections] = pattern(substr(line, 2, length(line) - 2))
    next
  }
  eq = index(line, "=")
  if (eq == 0 || sections == 0) next
  key = tolower(substr(line, 1, eq - 1)); sub(/[ \t]+$/, "", key)
  value = tolower(substr(line, eq + 1)); sub(/^[ \t]+/, "", value)
  if (!known(key, value)) fail("unsupported value " key " = " value)
  count[sections]++
  keys[sections, count[sections]] = key
  values[sections, count[sections]] = value
  next
}
{
  split("", props)
  for (s = 1; s <= sections; s++) {
    if ($0 !~ regex[s]) continue
    for (k = 1; k <= count[s]; k++) {
      if (values[s, k] == "unset") delete props[keys[s, k]]
      else props[keys[s, k]] = values[s, k]
    }
  }
  out = ""
  for (key in props) out = out key "=" props[key] ";"
  print $0 "\t" out
}
END { exit bad }
' "$work/editorconfig" "$work/paths" >"$work/props" || {
  sed 's/^/::error file=.editorconfig::/' "$work/awk-errors"
  exit 1
}

fail=0
# report <path> <line> <what>
report() {
  echo "::error file=$1,line=$2::$1:$2: $3"
  fail=1
}
# first <path> <awk pattern>: the number of the first matching line. The
# pattern goes through -v so that awk, not the shell, reads its escapes, and
# BINMODE keeps Windows builds of gawk from dropping carriage returns.
first() {
  LC_ALL=C awk -v BINMODE=3 -v re="$2" '$0 ~ re { print NR; exit }' "$1"
}

blob="$work/blob"
while IFS=$'\t' read -r path props; do
  git cat-file blob ":$path" >"$blob"
  if [[ "$props" == *"charset=utf-8;"* ]]; then
    if [ "$(head -c 3 "$blob" | od -An -tx1 | tr -d ' \n')" = efbbbf ]; then
      report "$path" 1 "starts with a byte order mark (charset = utf-8)"
    elif ! iconv -f UTF-8 -t UTF-8 "$blob" >/dev/null 2>&1; then
      report "$path" 1 "is not valid UTF-8 (charset = utf-8)"
    fi
  fi
  if [[ "$props" == *"end_of_line=lf;"* ]]; then
    n="$(first "$blob" '\r')"
    [ -z "$n" ] || report "$path" "$n" "has a carriage return (end_of_line = lf)"
  fi
  if [[ "$props" == *"insert_final_newline=true;"* ]] && [ -s "$blob" ] \
    && [ "$(tail -c 1 "$blob" | wc -l)" -eq 0 ]; then
    report "$path" "$(($(wc -l <"$blob") + 1))" "does not end with a newline (insert_final_newline = true)"
  fi
  if [[ "$props" == *"trim_trailing_whitespace=true;"* ]]; then
    n="$(first "$blob" '[ \t]\r?$')"
    [ -z "$n" ] || report "$path" "$n" "ends a line with whitespace (trim_trailing_whitespace = true)"
  fi
  if [[ "$props" == *"indent_style=space;"* ]]; then
    n="$(first "$blob" '^\t')"
    [ -z "$n" ] || report "$path" "$n" "indents with a tab (indent_style = space)"
  fi
  if [[ "$props" == *"indent_style=tab;"* ]]; then
    n="$(first "$blob" '^ ')"
    [ -z "$n" ] || report "$path" "$n" "indents with a space (indent_style = tab)"
  fi
done <"$work/props"

exit "$fail"
