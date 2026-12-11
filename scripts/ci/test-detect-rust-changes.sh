#!/usr/bin/env bash
# Regression tests for scripts/ci/detect-rust-changes.sh.
#
# The incident these lock down: a shallow checkout had no merge base, the
# three-dot diff failed inside an `if`, and the step still wrote rust=false,
# so the required Rust matrix silently skipped every PR. When the detector
# cannot compare, it must run the matrix.
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
detector="$here/detect-rust-changes.sh"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

new_repo() {
  local dir="$work/$1"
  git init -q "$dir"
  git -C "$dir" config user.email ci@example.invalid
  git -C "$dir" config user.name ci
  printf '%s\n' "$dir"
}

commit() {
  git -C "$1" add -A
  git -C "$1" commit -q -m "$2"
}

detect() {
  ( cd "$1" && EVENT_NAME="$2" BASE_REF="${3:-}" bash "$detector" 2>/dev/null )
}

passed=0

# Non-PR events always exercise the full matrix.
repo=$(new_repo non-pr)
printf 'fn main() {}\n' > "$repo/main.rs"
commit "$repo" init
[ "$(detect "$repo" schedule)" = "rust=true" ] || fail "schedule event must report rust=true"
passed=$((passed + 1))

# A Rust-only change against a shared base needs the matrix.
repo=$(new_repo rust-change)
mkdir -p "$repo/src"
printf 'fn a() {}\n' > "$repo/src/lib.rs"
commit "$repo" base
git -C "$repo" branch -m main
git -C "$repo" update-ref refs/remotes/origin/main "$(git -C "$repo" rev-parse main)"
git -C "$repo" checkout -q -b feature
printf 'fn a() { println!("x"); }\n' > "$repo/src/lib.rs"
commit "$repo" change
[ "$(detect "$repo" pull_request main)" = "rust=true" ] || fail "rust-only change must report rust=true"
passed=$((passed + 1))

# A docs-only change may skip the matrix.
repo=$(new_repo docs-change)
mkdir -p "$repo/src"
printf 'fn a() {}\n' > "$repo/src/lib.rs"
commit "$repo" base
git -C "$repo" branch -m main
git -C "$repo" update-ref refs/remotes/origin/main "$(git -C "$repo" rev-parse main)"
git -C "$repo" checkout -q -b docs
printf 'docs\n' > "$repo/README.md"
commit "$repo" docs
[ "$(detect "$repo" pull_request main)" = "rust=false" ] || fail "docs-only change must report rust=false"
passed=$((passed + 1))

# No merge base (the shallow-checkout incident) must fail open.
repo=$(new_repo no-merge-base)
printf 'fn a() {}\n' > "$repo/lib.rs"
commit "$repo" root
git -C "$repo" branch -m main
base_sha=$(git -C "$repo" rev-parse main)
git -C "$repo" checkout -q --orphan unrelated
printf 'fn b() {}\n' > "$repo/lib.rs"
commit "$repo" orphan
git -C "$repo" update-ref refs/remotes/origin/main "$base_sha"
[ "$(detect "$repo" pull_request main)" = "rust=true" ] || fail "missing merge base must report rust=true"
passed=$((passed + 1))

# A missing base ref must also fail open.
repo=$(new_repo no-base-ref)
printf 'fn a() {}\n' > "$repo/lib.rs"
commit "$repo" init
[ "$(detect "$repo" pull_request '')" = "rust=true" ] || fail "missing base ref must report rust=true"
passed=$((passed + 1))

echo "ok: $passed change-detector scenarios passed"
