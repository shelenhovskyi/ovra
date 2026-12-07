#!/bin/bash
# rustc wrapper of cloud sessions (scripts/cloud-env.sh installs it as
# ~/.cargo/bin/ovra-rustc-wrapper). With the shared compile cache set up in
# the cloud environment's variables (docs/cloud.md) it runs rustc through
# sccache; without it, rustc as is. Bash, not sh: dash drops variables whose
# names are not shell names, such as CARGO_BIN_EXE_ovra-daemon.
if [ -n "${SCCACHE_BUCKET:-}" ] && [ -n "${SCCACHE_ENDPOINT:-}" ] &&
  { [ -n "${AWS_SECRET_ACCESS_KEY:-}" ] || [ "${SCCACHE_S3_NO_CREDENTIALS:-}" = true ]; } &&
  command -v sccache >/dev/null; then
  export SCCACHE_REGION="${SCCACHE_REGION:-auto}"
  # A cache that cannot be reached must not fail the build: compile locally.
  export SCCACHE_IGNORE_SERVER_IO_ERROR=1
  exec sccache "$@"
fi
exec "$@"
