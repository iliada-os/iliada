#!/usr/bin/env bash
# Set Iliada's version everywhere it is written, and date the changelog.
#
#   scripts/bump-version.sh <new-version> [--skip-cargo-check]
#
# The version is MAJOR.MINOR.PATCH and must be higher than VERSION. Updated:
#   VERSION
#   Cargo.toml and apps/Cargo.toml ([workspace.package] version)
#   Cargo.lock, apps/Cargo.lock, nix/patches/cosmic-settings-iliada.Cargo.lock
#     (only the iliada-* crates of this repository, never third-party ones)
#   CHANGELOG.md ("## Unreleased" becomes "## <version> (YYYY-MM-DD)" under a
#     fresh, empty Unreleased section)
# Afterwards `cargo metadata --locked` proves both Cargo workspaces still match
# their lock files (needs the network or a filled Cargo cache; --skip-cargo-check
# leaves it out). Nothing is committed. ILIADA_RELEASE_DATE overrides the date.
set -euo pipefail

die() { echo "bump-version: $*" >&2; exit 1; }

NEW="" CARGO_CHECK=1
for arg in "$@"; do
  case "$arg" in
    --skip-cargo-check) CARGO_CHECK=0 ;;
    -h | --help) sed -n '2,16p' "$0"; exit 0 ;;
    -*) die "unknown option: $arg" ;;
    *) [ -z "$NEW" ] || die "one version only"; NEW=$arg ;;
  esac
done
[ -n "$NEW" ] || die "usage: scripts/bump-version.sh <new-version> [--skip-cargo-check]"

cd "$(dirname "$0")/.."

semver='^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$'
[[ "$NEW" =~ $semver ]] || die "not a version (MAJOR.MINOR.PATCH, like 0.2.8): $NEW"
OLD=$(tr -d '[:space:]' < VERSION)
[[ "$OLD" =~ $semver ]] || die "VERSION holds '$OLD', not MAJOR.MINOR.PATCH"

# NEW must be higher than OLD, compared part by part.
higher() {
  local IFS=.
  # shellcheck disable=SC2206
  local a=($1) b=($2) i
  for i in 0 1 2; do
    if ((a[i] > b[i])); then return 0; fi
    if ((a[i] < b[i])); then return 1; fi
  done
  return 1
}
higher "$NEW" "$OLD" || die "$NEW is not higher than the current version $OLD"

WORKSPACES=(Cargo.toml apps/Cargo.toml)
LOCKS=(Cargo.lock apps/Cargo.lock nix/patches/cosmic-settings-iliada.Cargo.lock)
FILES=(VERSION "${WORKSPACES[@]}" "${LOCKS[@]}" CHANGELOG.md)
for f in "${FILES[@]}"; do
  [ -f "$f" ] || die "missing $f"
done

# The changelog first: refuse before touching anything else.
notes=$(awk '
  /^## Unreleased[[:space:]]*$/ { inside = 1; next }
  inside && /^## / { exit }
  inside { print }
' CHANGELOG.md)
grep -q '^## Unreleased[[:space:]]*$' CHANGELOG.md || die "CHANGELOG.md has no '## Unreleased' section"
[ -n "$(printf '%s' "$notes" | tr -d '[:space:]')" ] || die "the Unreleased section of CHANGELOG.md is empty; write the release notes first"
grep -q "^## $NEW " CHANGELOG.md && die "CHANGELOG.md already has a section for $NEW"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
for f in "${FILES[@]}"; do
  mkdir -p "$tmp/before/$(dirname "$f")"
  cp "$f" "$tmp/before/$f"
done

# Replace a file only after its new content is complete.
replace() { # <file> <new content file>
  cat "$2" > "$1"
}

printf '%s\n' "$NEW" > VERSION

# [workspace.package] version in each Cargo workspace.
for f in "${WORKSPACES[@]}"; do
  awk -v old="$OLD" -v new="$NEW" '
    /^\[/ { section = $0 }
    section == "[workspace.package]" && $0 == "version = \"" old "\"" { $0 = "version = \"" new "\""; done++ }
    { print }
    END { if (done != 1) exit 3 }
  ' "$f" > "$tmp/out" || die "$f: no [workspace.package] version = \"$OLD\""
  replace "$f" "$tmp/out"
done

# The iliada-* packages of this repository in each lock file: those with no
# source line (path crates). Third-party crates (they have a source) stay.
for f in "${LOCKS[@]}"; do
  awk -v old="$OLD" -v new="$NEW" '
    function flush(   i, ours, line) {
      ours = (name ~ /^iliada-/ && !sourced)
      for (i = 1; i <= n; i++) {
        line = buf[i]
        if (ours && line ~ /^version = "/) {
          if (line != "version = \"" old "\"") { bad = bad " " name }
          line = "version = \"" new "\""
          changed++
        }
        print line
      }
      n = 0; name = ""; sourced = 0
    }
    /^\[\[package\]\]$/ { flush() }
    {
      buf[++n] = $0
      if ($0 ~ /^name = "/) { name = $0; sub(/^name = "/, "", name); sub(/"$/, "", name) }
      if ($0 ~ /^source = /) sourced = 1
    }
    END {
      flush()
      if (bad != "") { print "not at " old ":" bad > "/dev/stderr"; exit 4 }
      if (changed == 0) exit 3
    }
  ' "$f" > "$tmp/out" || die "$f: the iliada-* crates are missing or not all at $OLD"
  replace "$f" "$tmp/out"
done

# The changelog: the Unreleased notes move under the dated version.
date=${ILIADA_RELEASE_DATE:-$(date -u +%Y-%m-%d)}
[[ "$date" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || die "not a date (YYYY-MM-DD): $date"
awk -v heading="## $NEW ($date)" '
  !moved && /^## Unreleased[[:space:]]*$/ { print; print ""; print heading; moved = 1; next }
  { print }
' CHANGELOG.md > "$tmp/out"
replace CHANGELOG.md "$tmp/out"

# Every file must have changed, and no iliada-* path crate may be left behind.
for f in "${FILES[@]}"; do
  cmp -s "$f" "$tmp/before/$f" && die "$f did not change"
done
for f in "${LOCKS[@]}"; do
  left=$(awk -v old="$OLD" '
    /^\[\[package\]\]$/ { if (ours && v == old) print name; name = ""; v = ""; ours = 0; sourced = 0 }
    /^name = "iliada-/ { name = $3; ours = 1 }
    /^version = "/ { v = $3; gsub(/"/, "", v) }
    /^source = / { ours = 0 }
    END { if (ours && v == old) print name }
  ' "$f")
  [ -z "$left" ] || die "$f still has $OLD for: $left"
done

if [ "$CARGO_CHECK" = 1 ]; then
  for f in "${WORKSPACES[@]}"; do
    cargo metadata --locked --format-version 1 --manifest-path "$f" > /dev/null ||
      die "$f: the lock file no longer matches the workspace (cargo metadata --locked failed)"
  done
fi

echo "bump-version: $OLD -> $NEW (changelog dated $date)"
