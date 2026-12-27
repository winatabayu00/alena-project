#!/bin/sh
# Functional checks; none takes over the screen. ALENA_UI_TESTS=1 adds the UI tests, which need
# Xcode and drive the real app for about 5 minutes: do not use the mouse meanwhile.
set -eu
cd "$(dirname "$0")/.."
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --locked
if [ "$(uname)" = Darwin ] && [ -d /Applications/Xcode.app ]; then
  export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
  swift test --package-path apps/macos
  if [ "${ALENA_UI_TESTS:-}" = 1 ] && command -v xcodegen >/dev/null; then
    # The app leaves its daemon running by design; stop the ones these tests created,
    # also when a test fails and `set -e` ends the script.
    stop_test_daemons() {
      for lock in /tmp/al-ui-*/alenad.lock; do
        [ -f "$lock" ] || continue
        for pid in $(lsof -t "$lock"); do kill "$pid"; done
      done
    }
    trap stop_test_daemons EXIT
    (cd apps/macos && xcodegen generate --quiet &&
      xcodebuild -quiet -project Alena.xcodeproj -scheme AlenaApp -destination 'platform=macOS' -derivedDataPath .build/xcode test)
  fi
fi
if command -v herdr >/dev/null; then python3 -I scripts/smoke.py; fi
