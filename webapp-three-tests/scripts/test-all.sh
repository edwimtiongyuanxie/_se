#!/usr/bin/env bash
# Run all three test layers in order: unit -> API system -> Playwright E2E.
# Stops at the first failing layer (set -e) so the output points at the
# smallest broken layer first.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

echo "=== [1/3] 單元測試 Unit tests (Rust, cargo test --lib) ==="
cargo test --manifest-path server/Cargo.toml --lib

echo
echo "=== [2/3] 系統測試 System tests (Web API over HTTP, Node.js) ==="
cargo build --manifest-path server/Cargo.toml
node --test tests/system/api.test.mjs

echo
echo "=== [3/3] E2E 測試 (Playwright, headless Chromium) ==="
npx playwright test

echo
echo "全部三層測試通過 ✅"
