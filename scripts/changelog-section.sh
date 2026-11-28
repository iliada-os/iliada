#!/usr/bin/env bash
# Print the notes of one version from CHANGELOG.md (the lines under
# "## <version> (date)" up to the next "## " heading), for release notes.
#
#   scripts/changelog-section.sh 0.2.8
#
# Exits non-zero when that section is missing or empty.
set -euo pipefail
VERSION="${1:?usage: scripts/changelog-section.sh <version>}"
cd "$(dirname "$0")/.."
notes=$(awk -v v="$VERSION" '
  index($0, "## " v " ") == 1 || $0 == "## " v { inside = 1; next }
  inside && /^## / { exit }
  inside { print }
' CHANGELOG.md | sed -e '/./,$!d' | sed -e ':a' -e '/^\n*$/{$d;N;ba' -e '}')
[ -n "$(printf '%s' "$notes" | tr -d '[:space:]')" ] || {
  echo "changelog-section: no notes for $VERSION in CHANGELOG.md" >&2
  exit 1
}
printf '%s\n' "$notes"
