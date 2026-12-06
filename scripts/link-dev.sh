#!/bin/sh
# Linker for x86_64 Linux (.cargo/config.toml). Executables built outside
# the release profile, test binaries above all, link as position-dependent
# (-no-pie): a PIE test binary applies ~76k relocations, and faults in the
# pages they write, at every start, and nextest starts one process per test
# (about 0.8 ms of each test's ~2.7 ms CPU floor). Libraries (-shared, such
# as proc macros) and anything under a release folder link as rustc asked,
# so shipped builds keep ASLR.
for arg in "$@"; do
  case "$arg" in
    -shared | */release/*) exec cc "$@" ;;
    # rustc passes a long command line in a file.
    @*) grep -qE '^(-shared|.*/release/.*)$' "${arg#@}" && exec cc "$@" ;;
  esac
done
exec cc "$@" -no-pie
