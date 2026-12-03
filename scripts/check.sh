#!/usr/bin/env bash
#
# Runs Moshionly's checks on this computer: what GitHub runs for every pull
# request, plus clippy. GitHub runs them on Linux only, so this is how a
# change is checked on a Mac.
#
#   scripts/check.sh           format, build, tests, clippy
#   scripts/check.sh --app     on a Mac, also build the app and check it
#   scripts/check.sh --post    also record the result on GitHub
#   scripts/check.sh --help    every option
#
# The build goes where cargo puts it: set CARGO_TARGET_DIR to choose.

set -uo pipefail

script_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
repo_root=$(cd "$script_dir/.." && pwd -P)
readonly script_dir repo_root

with_app=0
post=0
# Set as the script goes.
results=()
failed=""
work_dir=""

usage() {
  cat <<EOF
Usage: scripts/check.sh [--app] [--post]

Runs the checks a change has to pass, on this computer:

  1. cargo fmt --all -- --check
  2. cargo build --workspace --all-targets --locked    (warnings are errors)
  3. cargo test --workspace --locked --no-fail-fast
  4. cargo clippy --workspace --all-targets --locked   (warnings are errors)
  5. the Figma plugin's tests, when Node.js is installed

  --app    On a Mac, also build Moshionly.app and its .dmg with an ad-hoc
           signature (scripts/release-mac.sh --ad-hoc) and check them.
  --post   Record the result on GitHub, on the commit that was checked, so a
           pull request shows it next to GitHub's own checks. Needs the
           GitHub CLI (gh), signed in, the commit pushed, and no changes
           that are not committed.
  --help   Show this text.

Every check runs even after one fails. The script ends with 0 when all
passed and 1 otherwise.
EOF
}

note() { printf '%s\n' "$*"; }
step() { printf '\n→ %s\n' "$*"; }

cleanup() {
  if [ -n "$work_dir" ] && [ -d "$work_dir" ]; then
    rm -rf "$work_dir"
  fi
}
trap cleanup EXIT

while [ $# -gt 0 ]; do
  case "$1" in
    --app) with_app=1 ;;
    --post) post=1 ;;
    -h | --help)
      usage
      exit 0
      ;;
    *)
      note "Unknown option: $1"
      note "Run scripts/check.sh --help for the options."
      exit 2
      ;;
  esac
  shift
done

cd "$repo_root" || exit 2

# Runs one check, and remembers how it went.
run() {
  local name="$1"
  shift
  step "$name"
  if "$@"; then
    results+=("passed   $name")
  else
    results+=("FAILED   $name")
    failed="${failed:+$failed, }$name"
  fi
}

skip() {
  results+=("skipped  $1 ($2)")
}

strict_build() {
  RUSTFLAGS="-D warnings" cargo build --workspace --all-targets --locked
}

mac_app() {
  work_dir=$(mktemp -d)
  local out="$work_dir/dist"
  scripts/release-mac.sh --ad-hoc --out "$out" || return 1
  codesign --verify --strict --deep "$out/Moshionly.app" || return 1
  case "$(codesign -dvvv "$out/Moshionly.app" 2>&1)" in
    *flags=*runtime*) ;;
    *)
      note "The app is not signed with the hardened runtime."
      return 1
      ;;
  esac
  plutil -lint "$out/Moshionly.app/Contents/Info.plist" || return 1
  "$out/Moshionly.app/Contents/MacOS/moshionly" --version || return 1
  local dmg
  dmg=$(ls "$out"/Moshionly-*.dmg) || return 1
  hdiutil verify -quiet "$dmg" || return 1
}

# What GitHub is told the checks are called: one name per system, so a Mac
# and a Linux run sit side by side on a pull request.
system_name() {
  case "$(uname -s)" in
    Darwin) echo "Mac" ;;
    Linux) echo "Linux" ;;
    *) uname -s ;;
  esac
}

# The commit the result belongs to. Changes that are not committed would make
# the result say something about a commit that was not what was checked.
if [ "$post" -eq 1 ]; then
  if ! command -v gh >/dev/null; then
    note "--post needs the GitHub CLI (gh). Install it, or run without --post."
    exit 2
  fi
  if [ -n "$(git status --porcelain --untracked-files=no)" ]; then
    note "--post needs every change to be committed, so the result matches a commit."
    note "Commit or stash your changes, or run without --post."
    exit 2
  fi
fi
commit=$(git rev-parse HEAD)

run "Format" cargo fmt --all -- --check
run "Build, with warnings as errors" strict_build
run "Tests" cargo test --workspace --locked --no-fail-fast
run "Clippy, with warnings as errors" \
  cargo clippy --workspace --all-targets --locked -- -D warnings

if command -v node >/dev/null; then
  run "Figma plugin tests" bash -c 'cd plugins/figma && node --test'
else
  skip "Figma plugin tests" "Node.js is not installed"
fi

if [ "$with_app" -eq 1 ]; then
  if [ "$(uname -s)" = "Darwin" ]; then
    run "Mac app, ad-hoc signed" mac_app
  else
    skip "Mac app" "this is not a Mac"
  fi
fi

printf '\nResults for %s\n' "$(git log -1 --format='%h %s' "$commit")"
for line in "${results[@]}"; do
  printf '  %s\n' "$line"
done

if [ -n "$(git status --porcelain --untracked-files=no)" ] || [ "$(git rev-parse HEAD)" != "$commit" ]; then
  changed=1
else
  changed=0
fi

if [ "$post" -eq 1 ]; then
  context="$(system_name) checks (run locally)"
  if [ "$changed" -eq 1 ]; then
    note ""
    note "The files changed while the checks ran, so nothing was recorded on GitHub."
  else
    if [ -z "$failed" ]; then
      state="success"
      description="Format, build, tests and clippy passed on a $(system_name)"
    else
      state="failure"
      description="Failed: $failed"
    fi
    repo=$(gh repo view --json nameWithOwner -q .nameWithOwner 2>/dev/null)
    if [ -n "$repo" ] && gh api "repos/$repo/statuses/$commit" \
      -f state="$state" -f context="$context" \
      -f description="${description:0:140}" >/dev/null 2>&1; then
      note ""
      note "Recorded on GitHub as \"$context\" for $(git rev-parse --short "$commit")."
    else
      note ""
      note "The result could not be recorded on GitHub. Is the commit pushed, and is gh signed in?"
      [ -z "$failed" ] && failed="recording the result"
    fi
  fi
fi

if [ -n "$failed" ]; then
  printf '\nNot everything passed: %s.\n' "$failed"
  exit 1
fi
printf '\nAll checks passed.\n'
