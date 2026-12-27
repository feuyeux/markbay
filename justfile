# Canonical task entrypoint for AI coding agents

default:
  @just --list

fmt:
  cargo fmt --all

check:
  cargo fmt --all -- --check
  cargo clippy --locked --workspace --all-targets --all-features -- -D warnings

test:
  cargo test --locked --workspace

dist:
  python3 scripts/build_dist.py

audit:
  ohmyrust audit --cwd . --strict --min-score 80

gate:
  ohmyrust gate --cwd . --strict --receipt

doctor:
  ohmyrust doctor --cwd .
