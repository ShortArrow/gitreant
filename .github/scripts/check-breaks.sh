#!/usr/bin/env bash
# Show that each test named in a break list fails when the place it pins is
# broken. A test that passes today only agrees with today's code; this
# breaks the code one place at a time and reports every break no test
# caught.
#
# Usage: check-breaks.sh [list [word...]]
#   list  the break list; tests/breaks.txt when omitted.
#   word  run only the breaks whose `break:` line contains one of these.
#
# The list holds records separated by blank lines; `#` starts a comment
# line. Each record has these lines, the value after one space:
#   break: what is broken, in plain words
#   file:  the file to edit
#   find:  text on one line of that file
#   with:  what replaces it; may be empty
#   nth:   `N of M` when `find` occurs M times and the Nth is meant;
#          omitted when it occurs once
#   run:   the `cargo test` selection, such as `--lib` or `--test server`
#   test:  the test expected to fail
#
# Every named test is first run on the code as it is and must pass. Then
# each break is applied, its test is run, and the file is put back. The run
# fails when a break is not caught, when its text is not found as often as
# the record says, or when a named test does not pass unbroken. A file
# with uncommitted changes is not edited. CARGO names the cargo to run.
set -euo pipefail
export LC_ALL=C

list="${1:-tests/breaks.txt}"
[ "$#" -gt 0 ] && shift
words=("$@")
cargo="${CARGO:-cargo}"
work="$(mktemp -d)"
edited=""
restore() {
  if [ -n "$edited" ]; then
    cp "$work/original" "$edited"
    edited=""
  fi
}
trap 'restore; rm -rf "$work"' EXIT

names=() files=() finds=() withs=() nths=() runs=() tests=()
name="" file="" find="" with="" nth="" run="" test_name=""
keep() {
  if [ -z "$name$file$find$run$test_name" ]; then
    return
  fi
  if [ -z "$name" ] || [ -z "$file" ] || [ -z "$find" ] || [ -z "$run" ] || [ -z "$test_name" ]; then
    echo "incomplete record near: ${name:-$file}" >&2
    exit 2
  fi
  local wanted=1
  if [ "${#words[@]}" -gt 0 ]; then
    wanted=0
    for word in "${words[@]}"; do
      case "$name" in *"$word"*) wanted=1 ;; esac
    done
  fi
  if [ "$wanted" -eq 1 ]; then
    names+=("$name") files+=("$file") finds+=("$find") withs+=("$with")
    nths+=("${nth:-1 of 1}") runs+=("$run") tests+=("$test_name")
  fi
  name="" file="" find="" with="" nth="" run="" test_name=""
}
while IFS= read -r line || [ -n "$line" ]; do
  line="${line%$'\r'}"
  case "$line" in
    "") keep ;;
    "#"*) ;;
    "break: "*) name="${line#break: }" ;;
    "file: "*) file="${line#file: }" ;;
    "find: "*) find="${line#find: }" ;;
    "with:") with="" ;;
    "with: "*) with="${line#with: }" ;;
    "nth: "*) nth="${line#nth: }" ;;
    "run: "*) run="${line#run: }" ;;
    "test: "*) test_name="${line#test: }" ;;
    *)
      echo "not a line of a record: $line" >&2
      exit 2
      ;;
  esac
done <"$list"
keep
if [ "${#names[@]}" -eq 0 ]; then
  echo "no break to run in $list" >&2
  exit 2
fi

# outcome <run> <test>...: run the tests and leave the output in $work/out.
outcome() {
  local selection="$1"
  shift
  # shellcheck disable=SC2086
  "$cargo" test --locked $selection -- "$@" >"$work/out" 2>&1 || true
}
# said <test> <ok or FAILED>: whether the last run printed that result.
said() {
  grep -Eq "^test ([A-Za-z0-9_]+::)*$1 \.\.\. $2\$" "$work/out"
}

problems=0
echo "== every named test on the code as it is"
done_runs=()
for i in "${!names[@]}"; do
  selection="${runs[$i]}"
  case " ${done_runs[*]:-} " in *" [$selection] "*) continue ;; esac
  done_runs+=("[$selection]")
  group=()
  for j in "${!names[@]}"; do
    if [ "${runs[$j]}" = "$selection" ]; then
      case " ${group[*]:-} " in *" ${tests[$j]} "*) ;; *) group+=("${tests[$j]}") ;; esac
    fi
  done
  outcome "$selection" "${group[@]}"
  for test_name in "${group[@]}"; do
    if said "$test_name" ok; then
      echo "ok: $test_name"
    else
      echo "FAIL: $test_name does not pass unbroken ($selection)"
      problems=$((problems + 1))
    fi
  done
done
if [ "$problems" -gt 0 ]; then
  tail -n 30 "$work/out"
  exit 1
fi

echo "== one break at a time"
for i in "${!names[@]}"; do
  file="${files[$i]}" find="${finds[$i]}" with="${withs[$i]}"
  which="${nths[$i]%% of *}" total="${nths[$i]##* of }"
  if ! git diff --quiet -- "$file"; then
    echo "FAIL: ${names[$i]}: $file has uncommitted changes"
    problems=$((problems + 1))
    continue
  fi
  content="$(cat "$file"; printf x)"
  content="${content%x}"
  without="${content//"$find"/}"
  count=$(((${#content} - ${#without}) / ${#find}))
  if [ "$count" -ne "$total" ] || [ "$which" -lt 1 ] || [ "$which" -gt "$total" ]; then
    echo "FAIL: ${names[$i]}: the text occurs $count times in $file, the record says ${nths[$i]}"
    problems=$((problems + 1))
    continue
  fi
  before="" rest="$content"
  for ((n = 1; n < which; n++)); do
    before="$before${rest%%"$find"*}$find"
    rest="${rest#*"$find"}"
  done
  cp "$file" "$work/original"
  edited="$file"
  printf '%s' "$before${rest%%"$find"*}$with${rest#*"$find"}" >"$file"
  outcome "${runs[$i]}" "${tests[$i]}"
  restore
  if said "${tests[$i]}" FAILED; then
    echo "caught: ${names[$i]} (${tests[$i]})"
  elif said "${tests[$i]}" ok; then
    echo "NOT CAUGHT: ${names[$i]} (${tests[$i]} still passes)"
    problems=$((problems + 1))
  else
    echo "FAIL: ${names[$i]}: ${tests[$i]} did not run; the last lines were:"
    tail -n 15 "$work/out"
    problems=$((problems + 1))
  fi
done

if [ "$problems" -gt 0 ]; then
  echo "$problems of ${#names[@]} breaks are not shown to be caught"
  exit 1
fi
echo "all ${#names[@]} breaks are caught"
