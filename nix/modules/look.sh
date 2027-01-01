# iliada-look: runs at every sign-in (nix/modules/desktop.nix explains what
# it is for; nix/tests/look.nix tries it). ILIADA_THEME_IDS names the themes.
base=${XDG_CONFIG_HOME:-$HOME/.config}/cosmic
sys=${ILIADA_LOOK_FROM:-/run/current-system/sw/share/cosmic}
saved=${XDG_STATE_HOME:-$HOME/.local/state}/iliada/look
# Someone new stays new until everything below is done: a first sign-in on a
# slow computer can be cut off half way, and the next one has to finish it.
if [ ! -e "$saved" ]; then
  mkdir -p "$saved"
  touch "$saved/first-time"
fi
new_person=false
[ ! -e "$saved/first-time" ] || new_person=true
# Write one setting the way cosmic-config does (into a folder of its own,
# then moved into place), so the running desktop sees it and never finds a
# file half written.
put_value() {
  mkdir -p "$base/$1/v1/.atomicwrite-iliada"
  printf '%s' "$3" > "$base/$1/v1/.atomicwrite-iliada/$2"
  mv "$base/$1/v1/.atomicwrite-iliada/$2" "$base/$1/v1/$2"
  rmdir "$base/$1/v1/.atomicwrite-iliada"
}
# The same for many files at once, with one program for all of them: one for
# each file took minutes on a slow computer.
#   put_files <folder> <file>...
put_files() {
  local to=$1/.atomicwrite-iliada
  shift
  [ $# -gt 0 ] || return 0
  rm -rf "$to"
  mkdir -p "$to"
  cp -L --no-preserve=mode "$@" "$to/"
  mv "$to"/* "${to%/*}/"
  rmdir "$to"
}
# Is all of <folder> as Iliada wrote it? Files that are missing do not count:
# a cut-off run left them out, and nobody changes a theme by deleting them.
#   ours <folder> <Iliada's own>
ours() {
  ! LC_ALL=C diff -rq "$1" "$2" | grep -qv "^Only in $2"
}
# Someone who picked a style keeps it: only the default style's own
# theme follows a newer Iliada. (Their theme can be the same as the
# one saved here, if it was the default when they picked it.)
style=$(cat "$base/org.iliada.Style/v1/style" 2>/dev/null | tr -d '"[:space:]')
follows=true
case "$style" in ""|mac) ;; *) follows=false ;; esac
comp=$base/com.system76.CosmicComp/v1
# Iliada's style has its own icons again. Someone who has had that style
# since before gets them too, once; what they pick later stays.
if [ "$style" = iliada ] && [ ! -e "$saved/greek-icons" ] \
  && [ ! -e "$base/com.system76.CosmicTk/v1/icon_theme" ]; then
  put_value com.system76.CosmicTk icon_theme '"Iliada"'
fi
mkdir -p "$saved" && touch "$saved/greek-icons"
# Someone new starts with the Mac behaviours of the default style:
# its shortcuts, a green button that opens full screen, trackpad
# gestures, and workspaces side by side. Someone who only updated
# keeps their keys. (Also written as Settings' own choices, so its
# "Also use Mac behaviour" shows them and can turn them off.)
# mac_shortcuts is written last: once it is there, this is done.
if $new_person && [ ! -e "$comp/mac_shortcuts" ] && $follows; then
  put_value com.system76.CosmicComp mac_gestures true
  put_value org.iliada.Style mac_shortcuts true
  put_value org.iliada.Style mac_gestures true
  put_value com.system76.CosmicTk maximize_full_screen true
  put_value org.iliada.Style maximize_full_screen true
  put_value org.iliada.Style mac_behaviour true
  put_value com.system76.CosmicComp workspaces \
    '(workspace_mode:OutputBound,workspace_layout:Horizontal,action_on_typing:None,workspace_wraparound:true)'
  put_value com.system76.CosmicComp mac_shortcuts true
fi
for id in $ILIADA_THEME_IDS; do
  for v in v1 v2; do
    src=$sys/$id/$v
    [ -d "$src" ] || continue
    dst=$base/$id/$v
    was=$saved/$id/$v
    mkdir -p "$dst" "$was"
    # What a cut-off run left behind is not a change the person made.
    rm -rf "$dst/.atomicwrite-iliada" "$was/.atomicwrite-iliada"
    if [ -z "$(ls -A "$dst")" ] || { $follows && { ours "$dst" "$src" || diff -rq "$dst" "$was" >/dev/null; }; }; then
      files=()
      for f in "$src"/*; do [ ! -f "$f" ] || files+=("$f"); done
      # Nothing to do when it is this Iliada's already.
      diff -rq "$src" "$was" >/dev/null || put_files "$was" "${files[@]}"
      diff -rq "$src" "$dst" >/dev/null || put_files "$dst" "${files[@]}"
    fi
  done
done
# Apps built on an older libcosmic (Document Reader) read the theme's
# version 1, with colours as numbers instead of "#RRGGBBAA". Iliada
# wrote only version 2, so they saved COSMIC's own theme there and
# drew in its cyan. Keep version 1 a copy of the person's theme (as
# Settings does when the style changes).
for id in com.system76.CosmicTheme.Dark com.system76.CosmicTheme.Light; do
  [ -d "$base/$id/v2" ] || continue
  files=()
  for f in "$base/$id/v2"/*; do [ ! -f "$f" ] || files+=("$f"); done
  [ ${#files[@]} -gt 0 ] || continue
  older=$(mktemp -d)
  gawk -v to="$older" 'FNR == 1 { n = split(FILENAME, part, "/"); if (out) close(out); out = to "/" part[n] }
  {
    while (match($0, /"#[0-9A-Fa-f]{6}([0-9A-Fa-f]{2})?"/)) {
      h = substr($0, RSTART + 2, RLENGTH - 3)
      a = length(h) == 8 ? strtonum("0x" substr(h, 7, 2)) / 255 : 1
      c = sprintf("(red: %.7f, green: %.7f, blue: %.7f, alpha: %.7f)", strtonum("0x" substr(h, 1, 2)) / 255, strtonum("0x" substr(h, 3, 2)) / 255, strtonum("0x" substr(h, 5, 2)) / 255, a)
      $0 = substr($0, 1, RSTART - 1) c substr($0, RSTART + RLENGTH)
    }
    print > out
  }' "${files[@]}"
  mkdir -p "$base/$id/v1"
  diff -rq "$older" "$base/$id/v1" >/dev/null || put_files "$base/$id/v1" "$older"/*
  rm -rf "$older"
done
# Dark mode for a new person. Leave a choice they already made.
mode=$base/com.system76.CosmicTheme.Mode/v1
sys_mode=$sys/com.system76.CosmicTheme.Mode/v1
if [ ! -e "$mode/is_dark" ] && [ -f "$sys_mode/is_dark" ]; then
  files=("$sys_mode/is_dark")
  [ ! -f "$sys_mode/auto_switch" ] || [ -e "$mode/auto_switch" ] || files+=("$sys_mode/auto_switch")
  put_files "$mode" "${files[@]}"
fi
# Early versions let COSMIC save its built-in dock settings at the
# first sign-in, with no room kept for the dock, so maximised windows
# went under it. Settings has no switch for this, so put it right
# once. Written as cosmic-config does, so the running dock sees it.
dockcfg=$base/com.system76.CosmicPanel.Dock/v1
if [ ! -e "$saved/dock-space" ] && [ "$(cat "$dockcfg/exclusive_zone" 2>/dev/null)" = false ]; then
  mkdir -p "$dockcfg/.atomicwrite-iliada"
  printf true > "$dockcfg/.atomicwrite-iliada/exclusive_zone"
  mv "$dockcfg/.atomicwrite-iliada/exclusive_zone" "$dockcfg/exclusive_zone"
  rmdir "$dockcfg/.atomicwrite-iliada"
fi
mkdir -p "$saved" && touch "$saved/dock-space"
# Files makes these on first open; if the large one is missing, the
# first pictures in a folder stay blank.
mkdir -p "$HOME/.cache/thumbnails/normal" "$HOME/.cache/thumbnails/large" \
  "$HOME/.cache/thumbnails/x-large" "$HOME/.cache/thumbnails/xx-large"
# Mac shortcuts stay off until Settings turns them on, but the
# compositor must find the key: without it, it logs an error and
# Super+Space stays the layout switch. Workspaces also needs the
# rest of the compositor defaults; a missing key makes its load fail.
sys_comp=$sys/com.system76.CosmicComp/v1
mkdir -p "$comp"
if [ -d "$sys_comp" ]; then
  files=()
  for src in "$sys_comp"/*; do
    [ ! -f "$src" ] || [ -e "$comp/${src##*/}" ] || files+=("$src")
  done
  put_files "$comp" "${files[@]}"
fi
# Until 0.2.25 apps that leave their title bar to the desktop (Qt's: VLC, OBS
# Studio) were told to draw their own, with another kind of buttons. Settings
# has no switch for it, so put it right once.
if [ ! -e "$saved/window-frames" ] && [ "$(cat "$comp/decoration_preference" 2>/dev/null)" = ClientSide ]; then
  put_value com.system76.CosmicComp decoration_preference ServerSide
fi
touch "$saved/window-frames"
[ -e "$comp/mac_shortcuts" ] || put_value com.system76.CosmicComp mac_shortcuts false
# Until 0.2.19 the Mac-like style left the workspaces one above the
# other on most computers, and Ctrl+Left and Right only work side by
# side. Put that right once, for those who use the Mac shortcuts.
if [ ! -e "$saved/workspaces-side-by-side" ] && [ "$(cat "$comp/mac_shortcuts")" = true ] \
  && grep -Eqs 'workspace_layout:[[:space:]]*Vertical' "$comp/workspaces"; then
  mkdir -p "$comp/.atomicwrite-iliada"
  sed -E 's/(workspace_layout:[[:space:]]*)Vertical/\1Horizontal/' "$comp/workspaces" \
    > "$comp/.atomicwrite-iliada/workspaces"
  mv "$comp/.atomicwrite-iliada/workspaces" "$comp/workspaces"
  rmdir "$comp/.atomicwrite-iliada"
fi
touch "$saved/workspaces-side-by-side"
# Top bars saved before 0.2.8 kept COSMIC's notifications button and
# its clock in the middle, so the clock didn't open the Notification
# Center and banners came down from the middle of the screen. Every
# style puts the Notification Center there (it shows the time), so
# an old button can only be left over: swap it, once.
bar=$base/com.system76.CosmicPanel.Panel/v1
if grep -qs '"com.system76.CosmicAppletNotifications"' "$bar/plugins_wings" \
  && ! grep -qs '"org.iliada.NotificationCenterApplet"' "$bar/plugins_wings"; then
  mkdir -p "$bar/.atomicwrite-iliada"
  sed 's/"com\.system76\.CosmicAppletNotifications"/"org.iliada.NotificationCenterApplet"/' \
    "$bar/plugins_wings" > "$bar/.atomicwrite-iliada/plugins_wings"
  mv "$bar/.atomicwrite-iliada/plugins_wings" "$bar/plugins_wings"
  if [ -f "$bar/plugins_center" ]; then
    sed -E 's/"com\.system76\.CosmicAppletTime",?[[:space:]]*//' \
      "$bar/plugins_center" > "$bar/.atomicwrite-iliada/plugins_center"
    mv "$bar/.atomicwrite-iliada/plugins_center" "$bar/plugins_center"
  fi
  rmdir "$bar/.atomicwrite-iliada"
fi
# Dock ids that changed with an Iliada update. Same replacements as
# migrate_dock (iliada-cli): Settings since 0.2.6, agora after that.
fav=$base/com.system76.CosmicAppList/v1/favorites
if [ -f "$fav" ]; then
  if grep -q '"org.iliada.Settings"' "$fav"; then
    if grep -q '"com.system76.CosmicSettings"' "$fav"; then
      grep -v '"org.iliada.Settings"' "$fav" > "$fav.new" && mv "$fav.new" "$fav"
    else
      sed -i 's/"org.iliada.Settings"/"com.system76.CosmicSettings"/' "$fav"
    fi
  fi
  if grep -q '"org.iliada.Store"' "$fav"; then
    if grep -q '"org.iliada.Agora"' "$fav"; then
      grep -v '"org.iliada.Store"' "$fav" > "$fav.new" && mv "$fav.new" "$fav"
    else
      sed -i 's/"org.iliada.Store"/"org.iliada.Agora"/' "$fav"
    fi
  fi
fi
# Everything is in place: the next sign-in is not the first.
rm -f "$saved/first-time"
