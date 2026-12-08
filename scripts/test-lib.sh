#!/usr/bin/env bash
# Tiny assertion helpers for the shell tests (scripts/*.test.sh). Source it; it runs nothing by itself.
#
#   . "$(dirname "$0")/test-lib.sh"
#   t_case "what is checked"          starts a case; the case name is printed on every failure
#   t_run <cmd...>                    runs a command, captures $T_OUT (stdout+stderr) and $T_RC, never aborts
#   t_eq <want> <got> [msg]           t_contains <haystack> <needle> [msg]    t_not_contains ...
#   t_rc <want>                       the last t_run exited with <want>
#   t_file_exists / t_no_file <path>
#   t_finish                          prints the summary and exits 1 when anything failed
#
# Each test script runs with `set -u` and no `set -e`, so one failing assertion does not hide the rest.

T_FAILS=0
T_CASES=0
T_CASE=""
T_OUT=""
T_RC=0

t_case() { T_CASE="$1"; T_CASES=$((T_CASES + 1)); }

t_fail() {
  T_FAILS=$((T_FAILS + 1))
  printf 'FAIL [%s]: %s\n' "$T_CASE" "$1" >&2
}

t_run() {
  T_RC=0
  T_OUT="$("$@" 2>&1)" || T_RC=$?
}

t_eq() {
  [ "$1" = "$2" ] || t_fail "${3:-values differ}: want '$1', got '$2'"
}

t_rc() {
  [ "$T_RC" -eq "$1" ] || t_fail "exit code: want $1, got $T_RC; output: $T_OUT"
}

t_contains() {
  case "$1" in
    *"$2"*) ;;
    *) t_fail "${3:-missing text}: '$2' is not in: $1" ;;
  esac
}

t_not_contains() {
  case "$1" in
    *"$2"*) t_fail "${3:-unexpected text}: '$2' is in: $1" ;;
  esac
}

t_file_exists() { [ -e "$1" ] || t_fail "${2:-expected a file}: $1 does not exist"; }
t_no_file() { [ ! -e "$1" ] || t_fail "${2:-expected no file}: $1 exists"; }

t_finish() {
  if [ "$T_FAILS" -ne 0 ]; then
    printf '%s: %d assertion(s) failed in %d case(s)\n' "$(basename "$0")" "$T_FAILS" "$T_CASES" >&2
    exit 1
  fi
  printf '%s: %d case(s) passed\n' "$(basename "$0")" "$T_CASES"
}
