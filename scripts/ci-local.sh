#!/usr/bin/env bash
# Run the CI checks that fail most often, before you push:
#
#   scripts/ci-local.sh         check formatting, clippy (server and web app),
#                               the tests, and cargo-deny if it is installed
#   scripts/ci-local.sh --fix   format the code instead of only checking it
#
# The rest of the pipeline (coverage gate, Semgrep, gitleaks, zizmor, CodeQL,
# release builds and the smoke test) runs on GitHub; see docs/ci-cd.md.
set -euo pipefail
cd "$(dirname "$0")/.."

fix=false
if [[ ${1:-} == --fix ]]; then fix=true; fi

step() { printf '\n==> %s\n' "$*"; }

if $fix; then
  step "cargo fmt"
  cargo fmt --all
else
  step "cargo fmt --check (run scripts/ci-local.sh --fix to format)"
  cargo fmt --all -- --check
fi

step "clippy: core and server, all targets"
cargo clippy --locked -p typing-core -p typing-server --all-targets -- -D warnings

step "clippy: web app (wasm32)"
cargo clippy --locked --target wasm32-unknown-unknown -p typing-coach -- -D warnings

step "tests"
cargo test --locked -p typing-core -p typing-server

if command -v cargo-deny >/dev/null 2>&1; then
  step "cargo deny check"
  cargo deny --locked check
else
  step "cargo deny: skipped (install it with: cargo install cargo-deny --locked)"
fi

printf '\nAll local checks passed.\n'
