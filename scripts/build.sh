#!/bin/sh
# Build the daemon, CLI and app. usage: scripts/build.sh [debug|release]
set -eu
cd "$(dirname "$0")/.."
mode=${1:-debug}
if [ "$mode" = release ]; then cargo build --release --locked; else cargo build --locked; fi
if [ "$(uname)" = Darwin ]; then swift build --package-path apps/macos -c "$mode"; fi
