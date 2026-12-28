#!/bin/sh
# Keep the documented entry point usable from any directory.
set -eu
exec python3 "$(dirname "$0")/headless.py" cpu
