# Usage: look-test.sh <look.sh>   (see look.nix; also runs by hand)
set -eu
look=$(realpath "$1")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
: "${ILIADA_THEME_IDS:=com.system76.CosmicTheme.Dark com.system76.CosmicTheme.Light com.system76.CosmicTheme.Dark.Builder com.system76.CosmicTheme.Light.Builder}"
export ILIADA_THEME_IDS ILIADA_LOOK_FROM=$work/system

# Iliada's own settings, with as many files as a real theme has.
for id in $ILIADA_THEME_IDS; do
  mkdir -p "$work/system/$id/v2"
  for n in $(seq 60); do echo "(base: \"#0A84FF80\", n: $n)" > "$work/system/$id/v2/key$n"; done
done
mkdir -p "$work/system/com.system76.CosmicTheme.Mode/v1" "$work/system/com.system76.CosmicComp/v1"
echo true > "$work/system/com.system76.CosmicTheme.Mode/v1/is_dark"
printf false > "$work/system/com.system76.CosmicComp/v1/mac_shortcuts"
echo '(workspace_layout:Vertical)' > "$work/system/com.system76.CosmicComp/v1/workspaces"
echo '[]' > "$work/system/com.system76.CosmicComp/v1/pinned_workspaces"
printf ServerSide > "$work/system/com.system76.CosmicComp/v1/decoration_preference"

# Count the programs a run starts.
mkdir "$work/bin"
for p in cp mv mkdir rmdir rm chmod basename gawk diff; do
  real=$(command -v $p)
  printf '#!%s\necho "%s $*" >> "$COUNT"\nexec %s "$@"\n' "$BASH" "$p" "$real" > "$work/bin/$p"
  chmod +x "$work/bin/$p"
done

person() { export HOME=$work/$1 XDG_CONFIG_HOME=$work/$1/.config XDG_STATE_HOME=$work/$1/.local/state; mkdir -p "$HOME"; base=$HOME/.config/cosmic; }
sign_in() { bash -e "$look"; }
is() { [ "$(cat "$base/$1")" = "$2" ] || { echo "$HOME: $1 is '$(cat "$base/$1" 2>&1)', not '$2'"; exit 1; }; }
dark=com.system76.CosmicTheme.Dark
has_mac() {
  is com.system76.CosmicComp/v1/mac_shortcuts true
  is com.system76.CosmicComp/v1/mac_gestures true
  is com.system76.CosmicTk/v1/maximize_full_screen true
  is org.iliada.Style/v1/mac_behaviour true
  grep -q Horizontal "$base/com.system76.CosmicComp/v1/workspaces"
}
whole_theme() {
  for id in $ILIADA_THEME_IDS; do diff -r "$work/system/$id/v2" "$base/$id/v2"; done
  is $dark/v1/key7 '(base: (red: 0.0392157, green: 0.5176471, blue: 1.0000000, alpha: 0.5019608), n: 7)'
}
nothing_left() { ! find "$HOME" -name '.atomicwrite*' | grep . || { echo "half-written files were left"; exit 1; }; }

echo "someone new gets the whole look and the Mac behaviour, quickly"
person new
COUNT=$work/count PATH=$work/bin:$PATH sign_in
has_mac; whole_theme; nothing_left
is com.system76.CosmicTheme.Mode/v1/is_dark true
is com.system76.CosmicComp/v1/pinned_workspaces '[]'
n=$(wc -l < "$work/count")
[ "$n" -lt 150 ] || { echo "it started $n programs"; exit 1; }
# The desktop reads its settings as they change, so it must never find one
# half written: each is made elsewhere, then moved into place.
! grep '^cp ' "$work/count" | grep -v '/\.atomicwrite-iliada/$' || { echo "copied straight into place"; exit 1; }

[ ! -e "$base/com.system76.CosmicTk/v1/icon_theme" ] || { echo "the Mac-like style got the Greek icons"; exit 1; }

echo "someone from before 0.2.25 gets the desktop's window buttons in every app, once"
person frames
mkdir -p "$base/com.system76.CosmicComp/v1"
printf ClientSide > "$base/com.system76.CosmicComp/v1/decoration_preference"
sign_in
is com.system76.CosmicComp/v1/decoration_preference ServerSide
printf ClientSide > "$base/com.system76.CosmicComp/v1/decoration_preference"
sign_in
is com.system76.CosmicComp/v1/decoration_preference ClientSide
nothing_left

echo "someone with the Iliada style gets its icons, once"
person greek
mkdir -p "$base/org.iliada.Style/v1"; printf '"iliada"' > "$base/org.iliada.Style/v1/style"
sign_in
is com.system76.CosmicTk/v1/icon_theme '"Iliada"'
rm "$base/com.system76.CosmicTk/v1/icon_theme"
sign_in
[ ! -e "$base/com.system76.CosmicTk/v1/icon_theme" ] || { echo "the icons came back after they were changed"; exit 1; }
person new

echo "the next sign-in writes nothing again"
touch "$work/now"; sleep 0.1
sign_in
! find "$base" -type f -newer "$work/now" | grep . || exit 1

echo "a first sign-in cut off anywhere is finished by the next one"
for stop in 1 5 20 40 60 80; do
  person "cut$stop"
  # After so many programs the next one ends the script, as a time limit does.
  printf '#!%s\necho mv >> "$COUNT"\n[ $(wc -l < "$COUNT") -le %s ] || kill -9 $PPID\nexec %s "$@"\n' \
    "$BASH" "$stop" "$(command -v mv)" > "$work/bin/mv"
  rm -f "$work/count"
  COUNT=$work/count PATH=$work/bin:$PATH sign_in 2>/dev/null || true
  sign_in
  has_mac; whole_theme; nothing_left
done

echo "a theme copied half way is completed"
person half
sign_in
rm "$base/$dark/v2/key4" "$base/$dark/v2/key9"
sign_in
whole_theme

echo "what a person chose stays"
person chose
sign_in
echo mine > "$base/$dark/v2/key3"
printf false > "$base/com.system76.CosmicComp/v1/mac_shortcuts"
echo false > "$base/com.system76.CosmicTheme.Mode/v1/is_dark"
sign_in
is $dark/v2/key3 mine
is com.system76.CosmicComp/v1/mac_shortcuts false
is com.system76.CosmicTheme.Mode/v1/is_dark false

echo "a cut-off first sign-in does not undo a style picked since"
person picked
mkdir -p "$HOME/.local/state/iliada/look" "$base/org.iliada.Style/v1" "$base/$dark/v2"
touch "$HOME/.local/state/iliada/look/first-time"
echo '"classic"' > "$base/org.iliada.Style/v1/style"
echo classic > "$base/$dark/v2/key1"
sign_in
is $dark/v2/key1 classic
is com.system76.CosmicComp/v1/mac_shortcuts false

echo "someone who only updated keeps their keys"
person updated
mkdir -p "$HOME/.local/state/iliada/look"
sign_in
is com.system76.CosmicComp/v1/mac_shortcuts false

echo "a newer Iliada refreshes a theme nobody changed, and only that"
person new; person2=$work/chose
echo newer > "$work/system/$dark/v2/key5"
sign_in
is $dark/v2/key5 newer
person chose; sign_in
is $dark/v2/key3 mine
echo "all right"
