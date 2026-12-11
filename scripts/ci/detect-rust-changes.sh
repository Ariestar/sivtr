#!/usr/bin/env bash
# Decide whether the required Rust matrix must run for the current change.
#
# Prints exactly one line, `rust=true` or `rust=false`, on stdout so the
# workflow can append it to $GITHUB_OUTPUT. Warnings go to stderr.
#
# The detector fails OPEN: when the comparison cannot be computed (no merge
# base, missing ref, diff error) it reports rust=true. A detector error must
# never skip the required matrix - a depth-1 checkout with no merge base once
# made every Rust PR green without compiling or testing anything.
set -euo pipefail

event_name="${EVENT_NAME:?EVENT_NAME is required}"
base_ref="${BASE_REF:-}"

# Paths whose change requires the full matrix. Keep in sync with the
# workflow triggers in .github/workflows/rust.yml.
rust_paths() {
  grep -Eq '^(src/|crates/|tests/|build\.rs|.*/build\.rs|Cargo\.toml|Cargo\.lock|rust-toolchain\.toml|\.github/workflows/rust\.yml|\.github/workflows/ai-review\.yml)'
}

# Non-PR events (schedule, workflow_dispatch) always exercise the full matrix.
if [ "$event_name" != "pull_request" ]; then
  echo "rust=true"
  exit 0
fi

if [ -z "$base_ref" ]; then
  echo "::warning::Change detector has no base ref; running the full Rust matrix." >&2
  echo "rust=true"
  exit 0
fi

if ! merge_base=$(git merge-base "origin/$base_ref" HEAD); then
  echo "::warning::No merge base with origin/$base_ref; running the full Rust matrix." >&2
  echo "rust=true"
  exit 0
fi

if ! changed=$(git diff --name-only "$merge_base" HEAD); then
  echo "::warning::Could not diff $merge_base..HEAD; running the full Rust matrix." >&2
  echo "rust=true"
  exit 0
fi

if rust_paths <<< "$changed"; then
  echo "rust=true"
else
  echo "rust=false"
fi
