# The Iliada desktop: COSMIC (Rust, Wayland, Smithay-based compositor).
# Iliada-specific shell pieces (trusted prompts, Applications browser,
# Privacy settings) are layered on top in Phase 2.
{ config, lib, pkgs, ... }:
let
  cfg = config.iliada.desktop;
  # Without link-time optimisation and with parallel code generation: the
  # same programs, much quicker to compile and a little slower to run. Only
  # for test machines (quickBuild below), never for people's computers.
  quick = pkg: pkg.overrideAttrs (old: {
    env = (old.env or { }) // {
      CARGO_PROFILE_RELEASE_LTO = "off";
      CARGO_PROFILE_RELEASE_CODEGEN_UNITS = "16";
    };
  });
  desktopApps = (if cfg.quickBuild then quick else lib.id) (pkgs.callPackage ../desktop-apps.nix { });
  # What COSMIC Settings needs of Iliada's source for its pages.
  iliadaSource = lib.fileset.toSource {
    root = ../..;
    fileset = lib.fileset.unions [ ../../Cargo.toml ../../Cargo.lock ../../crates ../../apps ];
  };
  # Iliada's wallpapers (nix/branding/wallpaper), one per style: Dunes
  # (Mac-like; the default), the calm sea (Iliada: Troy and the Achaean ships
  # in an evening haze), Ribbons (Classic); and the original wine-dark sea at
  # dusk.
  # The COSMIC style uses COSMIC's own nebula.
  # Print (and ⌘⇧3/4/5 with Mac shortcuts): a picture of the screen in
  # Pictures/Screenshots, then a note in plain words ("Saved in Pictures")
  # that opens the picture when clicked. COSMIC's own note showed the file's
  # full path, and its two ways saved to different folders.
  screenshot = pkgs.writeShellApplication {
    name = "iliada-screenshot";
    runtimeInputs = [ pkgs.cosmic-screenshot pkgs.libnotify pkgs.xdg-utils pkgs.xdg-user-dirs ];
    text = ''
      # --choose: the bar to pick an area, a window or the screen.
      interactive=false
      if [ "''${1:-}" = "--choose" ]; then interactive=true; fi
      pictures=$(xdg-user-dir PICTURES 2>/dev/null || true)
      dir="''${pictures:-$HOME/Pictures}/Screenshots"
      case "''${LC_ALL:-''${LC_MESSAGES:-''${LANG:-}}}" in
        el*)
          app="Στιγμιότυπο οθόνης"; saved="Αποθηκεύτηκε στις Εικόνες"; open="Άνοιγμα"
          # Where there are some already, the next one goes with them.
          rmdir "$dir" 2>/dev/null || true
          if [ ! -d "$dir" ]; then dir="''${dir%/*}/Στιγμιότυπα"; fi ;;
        *) app="Screenshot"; saved="Saved in Pictures"; open="Open" ;;
      esac
      mkdir -p "$dir"
      path=$(cosmic-screenshot --interactive="$interactive" --notify=false --save-dir "$dir") || path=
      # Nothing saved: cancelled, or copied to the clipboard instead.
      if [ -z "$path" ] || [ ! -e "$path" ]; then
        rmdir "$dir" 2>/dev/null || true
        exit 0
      fi
      action=$(notify-send --app-name="$app" --icon=com.system76.CosmicScreenshot --action="default=$open" "$saved" || true)
      if [ "$action" = default ]; then xdg-open "$path"; fi
    '';
  };
  wallpaper = pkgs.runCommand "iliada-wallpaper" { nativeBuildInputs = [ pkgs.librsvg ]; } ''
    mkdir -p $out/share/backgrounds/iliada
    for w in calm-sea ribbons dunes wine-dark-sea; do
      rsvg-convert -w 3840 ${../branding/wallpaper}/$w.svg -o $out/share/backgrounds/iliada/$w.png
    done
  '';
  # Settings → Style's pictures: each style's wallpaper with a sketch of its
  # layout (bar, dock or taskbar) and a window in its colours.
  stylePreviews = pkgs.runCommand "iliada-style-previews" { nativeBuildInputs = [ pkgs.imagemagick ]; } ''
    mkdir -p $out/share/iliada/styles
    # preview <id> <wallpaper> <window> <accent> <layout: dock|taskbar>
    preview() {
      args=(-resize 480x270^ -gravity center -extent 480x270 -gravity northwest)
      if [ "$5" = taskbar ]; then
        args+=(-fill '#141414E0' -draw "rectangle 0,244 480,270")
        for x in 196 216 236 256 276; do args+=(-fill '#FFFFFF60' -draw "roundrectangle $x,250 $((x+12)),262 3,3"); done
        args+=(-fill "$4" -draw "roundrectangle 216,250 228,262 3,3")
      else
        args+=(-fill '#101010B0' -draw "rectangle 0,0 480,14")
        args+=(-fill '#1C1C1CD8' -draw "roundrectangle 160,234 320,262 12,12")
        for x in 176 200 224 248 272 296; do args+=(-fill '#FFFFFF60' -draw "roundrectangle $x,240 $((x+14)),256 4,4"); done
        args+=(-fill "$4" -draw "roundrectangle 224,240 238,256 4,4")
      fi
      args+=(-fill "$3" -draw "roundrectangle 64,42 372,214 10,10")
      args+=(-fill '#FFFFFF14' -draw "roundrectangle 72,64 160,206 6,6")
      if [ "$1" = mac ]; then
        args+=(-fill '#FF5F57' -draw "circle 76,53 79,53" -fill '#FEBC2E' -draw "circle 87,53 90,53")
        args+=(-fill '#28C840' -draw "circle 98,53 101,53")
      fi
      args+=(-fill "$4" -draw "roundrectangle 78,76 154,88 4,4")
      for y in 96 112 128 144; do args+=(-fill '#FFFFFF40' -draw "roundrectangle 78,$y 140,$((y+6)) 3,3"); done
      for y in 76 96 116 136 156 176; do args+=(-fill '#FFFFFF30' -draw "roundrectangle 172,$y 356,$((y+8)) 3,3"); done
      args+=(-fill "$4" -draw "roundrectangle 300,190 356,204 6,6")
      magick "$2" "''${args[@]}" $out/share/iliada/styles/$1.png
    }
    w=${wallpaper}/share/backgrounds/iliada
    preview iliada $w/calm-sea.png '#1B1B1BF2' '#D6A257' dock
    preview cosmic ${pkgs.cosmic-wallpapers}/share/backgrounds/cosmic/orion_nebula_nasa_heic0601a.jpg '#1B1B1BF2' '#63D0DF' dock
    preview classic $w/ribbons.png '#202020F2' '#4CA0E0' taskbar
    preview mac $w/dunes.png '#121212F2' '#0A84FF' dock
  '';
  themeIds = "com.system76.CosmicTheme.Dark com.system76.CosmicTheme.Light com.system76.CosmicTheme.Dark.Builder com.system76.CosmicTheme.Light.Builder";
  # COSMIC's apps under plain names, in English and Greek (left out when a
  # system excludes the app).
  renamedApps = lib.filter (a: !(lib.elem a.pkg config.environment.cosmic.excludePackages)) [
    { pkg = pkgs.cosmic-settings; id = "com.system76.CosmicSettings"; name = "Settings"; el = "Ρυθμίσεις"; about = "Change how your computer looks and works"; aboutEl = "Αλλάξτε την εμφάνιση και τη λειτουργία του υπολογιστή"; }
    { pkg = pkgs.cosmic-files; id = "com.system76.CosmicFiles"; name = "Files"; el = "Αρχεία"; about = "Find and open your files and folders"; aboutEl = "Βρείτε και ανοίξτε τα αρχεία και τους φακέλους σας"; }
    { pkg = pkgs.cosmic-edit; id = "com.system76.CosmicEdit"; name = "Text Editor"; el = "Επεξεργασία κειμένου"; about = "Write and edit plain text"; aboutEl = "Γράψτε και επεξεργαστείτε απλό κείμενο"; }
    { pkg = pkgs.cosmic-term; id = "com.system76.CosmicTerm"; name = "Terminal"; el = "Τερματικό"; about = "Type commands for your computer"; aboutEl = "Πληκτρολογήστε εντολές για τον υπολογιστή"; }
    { pkg = pkgs.cosmic-player; id = "com.system76.CosmicPlayer"; name = "Media Player"; el = "Αναπαραγωγή πολυμέσων"; about = "Play videos and music"; aboutEl = "Αναπαραγωγή βίντεο και μουσικής"; }
    { pkg = pkgs.cosmic-viewer; id = "com.system76.CosmicViewer"; name = "Photos"; el = "Φωτογραφίες"; about = "Look at your pictures"; aboutEl = "Δείτε τις εικόνες σας"; }
    { pkg = pkgs.cosmic-monitor; id = "com.system76.CosmicMonitor"; name = "System Monitor"; el = "Εποπτεία συστήματος"; about = "See what is running and how busy your computer is"; aboutEl = "Δείτε τι τρέχει και πόσο απασχολημένος είναι ο υπολογιστής"; }
    { pkg = pkgs.cosmic-reader; id = "com.system76.CosmicReader"; name = "Document Reader"; el = "Ανάγνωση εγγράφων"; about = "Read PDFs and other documents"; aboutEl = "Διαβάστε PDF και άλλα έγγραφα"; }
    { pkg = pkgs.cosmic-screenshot; id = "com.system76.CosmicScreenshot"; name = "Screenshot"; el = "Στιγμιότυπο οθόνης"; about = "Take a picture of your screen"; aboutEl = "Τραβήξτε μια εικόνα της οθόνης σας"; }
    { pkg = pkgs.cosmic-workspaces-epoch; id = "com.system76.CosmicWorkspaces"; name = "Workspaces"; el = "Χώροι εργασίας"; about = "See and switch your workspaces"; aboutEl = "Δείτε και αλλάξτε τους χώρους εργασίας σας"; }
  ];
in
{
  options.iliada.desktop = {
    enable = lib.mkEnableOption "the Iliada desktop (COSMIC)";
    autoLoginUser = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      example = "iliada";
      description = "Log this user in automatically (kiosk / test VMs).";
    };
    setupAssistant = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = "Open the Setup Assistant (restore a backup, turn backups on) at each user's first login.";
    };
    quickBuild = lib.mkOption {
      type = lib.types.bool;
      default = false;
      internal = true;
      description = ''
        Build the patched COSMIC programs and Iliada's desktop apps without
        link-time optimisation, so they compile in a fraction of the time.
        For the system tests; installed computers keep the optimised build.
      '';
    };
  };

  config = lib.mkIf cfg.enable {
    # COSMIC Files shows Iliada .app bundles as apps (their own icon, name
    # without ".app"), launches them sandboxed on open, and never treats them
    # as drop targets. See nix/patches/cosmic-files-app-bundles.patch.
    nixpkgs.overlays = [
      (final: prev: let
        # Window buttons (libcosmic's header bar, which each app builds in
        # itself): red, yellow and green circles on the left for the Mac-like
        # style, and a maximize button that opens full screen. Both follow
        # COSMIC's toolkit settings, so open apps change at once. Only the
        # apps with windows are patched; the bar's applets have no buttons.
        patchLibcosmicWith = libcosmicPatch: pkg: pkg.overrideAttrs (old: {
          postPatch = (old.postPatch or "") + ''
            # Vendored crates are at the top, or a folder down for git sources.
            lc=
            for f in "$cargoDepsCopy"/libcosmic-*/src/widget/header_bar.rs \
                     "$cargoDepsCopy"/*/libcosmic-*/src/widget/header_bar.rs; do
              [ -f "$f" ] && lc=''${f%/src/widget/header_bar.rs}
            done
            chmod -R u+w "$lc"
            patch -d "$lc" -p1 < ${libcosmicPatch}
          '';
        });
        # While an app asks something ("Save changes?"), typing no longer
        # reaches the text behind the question.
        patchLibcosmic = pkg: patchQuietExit (patchMenuKeys (patchHover (patchWindows pkg)));
        # With Mac shortcuts on, menus say ⌘C and not "Ctrl + C".
        # Command Backspace clears a text field up to its start.
        patchMenuKeys = pkg:
          patchLibcosmicWith ../patches/libcosmic-delete-to-start.patch
            (patchLibcosmicWith ../patches/libcosmic-mac-key-names.patch pkg);
        patchWindows = pkg:
          patchLibcosmicWith ../patches/libcosmic-dialog-keys.patch
            (patchLibcosmicWith ../patches/libcosmic-window-buttons.patch pkg);
        # A button lights up when the pointer is on it and goes out when it
        # leaves, also when a menu above it closed. The bar's icons stayed lit.
        patchHover = patchLibcosmicWith ../patches/libcosmic-button-hover.patch;
        # Keyboard layouts by their names in the session's language, for a
        # program that lists them: the lines for the end of its postPatch.
        keyboardNames = pkgs: file: ''
            translations=${pkgs.xkeyboard_config}/share/locale
            [ -e "$translations/el/LC_MESSAGES/xkeyboard-config.mo" ]
            sed -i -E 's/(xkb_(layout|variant)\.description\(\))\.to_owned\(\)/iliada_keyboard_name(\1)/' ${file}
            [ "$(grep -c iliada_keyboard_name ${file})" = 2 ]
            sed "s|@translations@|$translations|" ${../keyboard-names.rs} >> ${file}
        '';
        # Apps now and then crashed as they closed, or as their last window did,
        # and filled the log when the desktop was gone. Every program with this
        # toolkit needs it (the system-desktop test looks for one without).
        patchQuietExit = pkg: pkg.overrideAttrs (old: {
          postPatch = (old.postPatch or "") + ''
            iw=
            for f in "$cargoDepsCopy"/iced_winit-*/src/platform_specific/wayland/event_loop/mod.rs \
                     "$cargoDepsCopy"/*/iced_winit-*/src/platform_specific/wayland/event_loop/mod.rs; do
              [ -f "$f" ] && iw=''${f%/src/platform_specific/wayland/event_loop/mod.rs}
            done
            chmod -R u+w "$iw"
            patch -d "$iw" -p1 < ${../patches/iced-winit-quiet-exit.patch}
          '';
        });
        # An event for something another thread had just closed crashed the
        # program, now and then. It is mended in wayland-backend 0.3.16, which
        # most programs have (the system-desktop test looks for one without).
        # Once a program has it too, the patch no longer applies: then this goes.
        patchClosedInBetween = pkg: pkg.overrideAttrs (old: {
          postPatch = (old.postPatch or "") + ''
            backend=
            for d in "$cargoDepsCopy"/wayland-backend-* "$cargoDepsCopy"/*/wayland-backend-*; do
              [ -d "$d" ] && backend=$d
            done
            chmod -R u+w "$backend"
            patch -d "$backend" -p1 < ${../patches/wayland-backend-closed-in-between.patch}
          '';
        });
        # The app's own name as Iliada gives it ("Files", not "COSMIC Files")
        # in its window title and About, in English and Greek, as in the dock
        # (renamedApps). Extra sed commands ($2) come first.
        plainName = extra: pkg: pkg.overrideAttrs (old: {
          postPatch = (old.postPatch or "") + ''
            find . -path '*/i18n/en/*.ftl' -o -path '*/i18n/el/*.ftl' | while read -r f; do
              sed -i -E ${lib.escapeShellArg extra}'
                /^(cosmic-files|cosmic-text-editor|cosmic-terminal|xdg-name|app-name|menu-about) =/ { s/COSMIC //; s/ COSMIC// }' "$f"
            done
          '';
        });
      in {
        cosmic-files = patchLibcosmic (plainName "" (prev.cosmic-files.overrideAttrs (old: {
          patches = (old.patches or [ ]) ++ [
            ../patches/cosmic-files-app-bundles.patch
            # A file that no app opens: ask which app, not nothing at all.
            ../patches/cosmic-files-ask-how-to-open.patch
            # While a question is open, keys are for it: Delete trashed the
            # file behind it. And its Open button is never cut off.
            ../patches/cosmic-files-keys-for-the-question.patch
            # A double-clicked archive unpacks beside itself, into one folder.
            ../patches/cosmic-files-unpack-here.patch
            # ⌘Z takes back the last thing: deleted, renamed, moved, made.
            ../patches/cosmic-files-undo.patch
            ../patches/cosmic-files-not-in-its-own-list.patch
            # An empty Trash says so, not "Empty folder".
            ../patches/cosmic-files-empty-trash.patch
            # "3 items" and Applications in Greek too.
            ../patches/cosmic-files-greek.patch
            # An open window follows the colour of the icons.
            ../patches/cosmic-files-icon-colours.patch
          ];
          # The heading over the dates touched the next one.
          postPatch = (old.postPatch or "") + ''
            substituteInPlace i18n/el/cosmic_files.ftl \
              --replace-fail $'\nmodified = Ημερομηνία τροποποίησης\n' $'\nmodified = Τροποποίηση\n'
          '';
        })));
        # A new document is offered a name to save it under, and Esc cancels
        # the question about saving. The left and right arrows leave selected
        # text at its start or end, and Command Backspace clears the line.
        cosmic-edit = patchLibcosmic (plainName "" (prev.cosmic-edit.overrideAttrs (old: {
          patches = (old.patches or [ ]) ++ [
            ../patches/cosmic-edit-esc-cancels.patch
            ../patches/cosmic-edit-arrows-leave-selection.patch
            # Line numbers are for code; notes start without them.
            ../patches/cosmic-edit-notes-without-line-numbers.patch
            ../patches/cosmic-edit-esc-leaves-full-screen.patch
            # Save works for a document without a name yet.
            ../patches/cosmic-edit-save-when-closing.patch
          ];
          postPatch = (old.postPatch or "") + ''
            substituteInPlace src/main.rs --replace-fail \
              'None => (String::new(), None),' \
              'None => (format!("{}.txt", fl!("new-document")), None),'
          '';
        })));
        cosmic-term = patchLibcosmic (plainName "" prev.cosmic-term);
        # On a slow disk the first video showed a music note and no picture,
        # and its own full screen came back without a title bar.
        cosmic-player = patchLibcosmic (plainName "" (prev.cosmic-player.overrideAttrs (old: {
          patches = (old.patches or [ ]) ++ [
            ../patches/cosmic-player-slow-start-and-full-screen.patch
            # Another song asked for plays in the same window.
            ../patches/cosmic-player-open-uri.patch
            # Its window is called after what plays, or else after the app.
            ../patches/cosmic-player-window-title.patch
          ];
        })));
        cosmic-viewer = patchLibcosmic (plainName "s/COSMIC Viewer/Photos/; s/την Προβολή εικόνων COSMIC/τις Φωτογραφίες/; s/Προβολή εικόνων COSMIC/Φωτογραφίες/;" (prev.cosmic-viewer.overrideAttrs (old: {
          # Photos without a picture says what it is for, and Command Z
          # brings back a picture that was moved to the Trash. It shows the
          # folders in Pictures too, where screenshots go.
          patches = (old.patches or [ ]) ++ [
            ../patches/cosmic-viewer-empty-and-undo.patch
            # A damaged picture is named, not "No pictures here yet".
            ../patches/cosmic-viewer-damaged-picture.patch
            # Its window has a name without a picture too.
            ../patches/cosmic-viewer-window-title.patch
          ];
        })));
        cosmic-monitor = patchLibcosmic (plainName "s/COSMIC Monitor/System Monitor/; s/Εποπτεία COSMIC/Εποπτεία συστήματος/;" (prev.cosmic-monitor.overrideAttrs (old: {
          patches = (old.patches or [ ]) ++ [
            # Programs by their own names, not ".cosmic-comp-wrapped", and
            # the network in words, not "rx" and "tx".
            ../patches/cosmic-monitor-names.patch
          ];
        })));
        # File dialogs (Open, Save) come from the desktop portal.
        # The screenshot permission question shows COSMIC's camera, not a blank square.
        xdg-desktop-portal-cosmic = patchLibcosmic (prev.xdg-desktop-portal-cosmic.overrideAttrs (old: {
          patches = (old.patches or [ ]) ++ [ ../patches/cosmic-portal-screenshot-icon.patch ];
        }));
        # The portal that asks those questions has no Greek of its own.
        xdg-desktop-portal = prev.xdg-desktop-portal.overrideAttrs (old: {
          nativeBuildInputs = (old.nativeBuildInputs or [ ]) ++ [ final.gettext ];
          # The portal's own tests start a sandbox that this build cannot
          # open, so a rebuild for the Greek translation would fail them.
          doCheck = false;
          postInstall = (old.postInstall or "") + ''
            mkdir -p $out/share/locale/el/LC_MESSAGES
            msgfmt -o $out/share/locale/el/LC_MESSAGES/xdg-desktop-portal.mo ${../i18n/xdg-desktop-portal-el.po}
          '';
        });
        # The Notification Center (ADR 0010): iliada-notifyd owns
        # org.freedesktop.Notifications and hands the banners to show to
        # COSMIC's notification daemon, which answers on
        # org.iliada.NotificationBanners instead, and places them next to
        # the Notification Center's button in the top bar.
        # The dock reads the installed apps once, at login: an app pinned as
        # it is installed (Google Chrome from Welcome) showed as a blank gear
        # until the next login. It now looks again when its favorites change.
        # The top bar and dock redrew only what changed, trusting the
        # graphics driver's buffer age. Some drivers (Intel HD Graphics,
        # software rendering) report it wrongly, so the clear area beside
        # the dock showed stale memory as coloured specks. They now redraw
        # whole; they draw seldom, so it costs nothing people notice.
        cosmic-panel = prev.cosmic-panel.overrideAttrs (old: {
          patches = (old.patches or [ ]) ++ [
            ../patches/cosmic-panel-full-redraw.patch
            # A slow first sign-in can take longer than five seconds before
            # the notification daemon is listening.
            ../patches/cosmic-panel-notifications-wait.patch
            # A new style is many settings files, written one after another.
            # The bar and dock closed and started again for each; now they
            # wait for the last one and change once.
            ../patches/cosmic-panel-settled-settings.patch
            # The old bar and dock stay on the screen, as a picture, until the
            # new ones have drawn themselves. There were none for a second or
            # two after every change of style.
            ../patches/cosmic-panel-keep-the-old-bar.patch
            # Without a graphics chip there is no frosted glass. The bar's menus
            # were not told, and showed what was behind them.
            ../patches/cosmic-panel-solid-menus.patch
            # The clock opens the Notifications panel, which is a window: a menu
            # of the bar that was open stayed, behind the panel.
            ../patches/cosmic-panel-one-menu.patch
          ];
        });
        # A new wallpaper is drawn over the old one. COSMIC took the old one
        # away first, and the screen was grey while the picture loaded.
        cosmic-bg = prev.cosmic-bg.overrideAttrs (old: {
          patches = (old.patches or [ ]) ++ [ ../patches/cosmic-bg-keep-old-picture.patch ];
        });
        # Opening the workspace overview again just after closing it crashed
        # it: a picture still on its way from the first time was used in the
        # second, or the next was asked for before the last was gone.
        # It also counted as open with nothing on the screen, and the next
        # click did nothing. Closed before it was quite open, it stayed.
        cosmic-workspaces-epoch = patchClosedInBetween (patchQuietExit (prev.cosmic-workspaces-epoch.overrideAttrs (old: {
          patches = (old.patches or [ ]) ++ [
            ../patches/cosmic-workspaces-old-frames.patch
            # The icons of the style in use, also after it changed.
            ../patches/cosmic-workspaces-style-icons.patch
          ];
        })));
        cosmic-applets = patchQuietExit (patchHover (prev.cosmic-applets.overrideAttrs (old: {
          patches = (old.patches or [ ]) ++ [
            ../patches/cosmic-app-list-new-apps.patch
            # The dock's menus: another icon's opens at the first click, they
            # close once something is chosen, and an app that has only one
            # window does not offer a new one. Open and Save windows and the
            # system's questions get no icon of their own.
            ../patches/cosmic-app-list-one-menu.patch
            # An app that takes its time to open: its icon hops until the
            # window comes, and another click does not open it twice.
            ../patches/cosmic-app-list-starting.patch
            # As on a Mac, the top bar shows the keyboard layout ("us") only
            # when there is more than one to switch between.
            ../patches/cosmic-applets-input-sources-one-layout.patch
            # Search and Applications asked the theme for a 24 px icon, then
            # the dock drew it at 48, so those two looked soft.
            ../patches/cosmic-panel-button-icon-size.patch
            # Search in the top bar is a magnifier, as on a Mac.
            ../patches/cosmic-applets-search-icon.patch
            # No brightness sliders (at 0% and "NaN%") on a computer whose
            # screen and keyboard cannot be dimmed.
            ../patches/cosmic-applets-no-light-no-slider.patch
            # Sleep, Restart and Shut Down in words, not only as icons.
            ../patches/cosmic-applets-power-words.patch
            # With Mac shortcuts on, the power menu names those keys.
            ../patches/cosmic-applets-power-mac-keys.patch
            # "Sound Settings…" and the like close the menu they are in.
            ../patches/cosmic-applets-menus-close.patch
            # A click on an open app in the dock closes the workspace overview
            # and goes to the window.
            ../patches/cosmic-app-list-goes-to-window.patch
          ];
          # The dock's menu in a Mac's words: Open, not Run, and Keep in
          # Dock, not Pin to app tray.
          postPatch = (old.postPatch or "") + ''
            substituteInPlace cosmic-app-list/i18n/en/cosmic_app_list.ftl \
              --replace-fail "pin = Pin to app tray" "pin = Keep in Dock" \
              --replace-fail "run = Run" "run = Open" \
              --replace-fail "run-on = Run on" "run-on = Open on"
            substituteInPlace cosmic-app-list/i18n/el/cosmic_app_list.ftl \
              --replace-fail "pin = Καρφίτσωμα στην περιοχή εφαρμογών" "pin = Διατήρηση στην μπάρα εφαρμογών" \
              --replace-fail "run = Εκτέλεση" "run = Άνοιγμα" \
              --replace-fail "run-on = Εκτέλεση με" "run-on = Άνοιγμα με"
            substituteInPlace cosmic-applet-power/i18n/en/cosmic_applet_power.ftl \
              --replace-fail "lock-screen-shortcut = Super + Escape" "lock-screen-shortcut = Win/⌘ + Esc" \
              --replace-fail "log-out-shortcut = Super + Shift + Escape" "log-out-shortcut = Win/⌘ + Shift + Esc"
            substituteInPlace cosmic-applet-power/i18n/el/cosmic_applet_power.ftl \
              --replace-fail "log-out-shortcut = Super + Shift + Escape" "log-out-shortcut = Win/⌘ + Shift + Esc" \
              --replace-fail "lock-screen-shortcut = Super + Escape" "lock-screen-shortcut = Win/⌘ + Esc"
            # The name it has in Settings.
            substituteInPlace cosmic-applet-bluetooth/i18n/el/cosmic_applet_bluetooth.ftl \
              --replace-fail Bluetooth Μπλουτούθ
            ${keyboardNames final "cosmic-applet-input-sources/src/lib.rs"}
          '';
        })));
        # Applications in the order of the alphabet: "agora" first, not last.
        cosmic-app-library = patchQuietExit (patchHover (prev.cosmic-app-library.overrideAttrs (old: {
          patches = (old.patches or [ ]) ++ [
            ../patches/cosmic-app-library-alphabet.patch
            # A name is as long as its letters: Greek ones were cut early.
            ../patches/cosmic-app-library-whole-names.patch
            # A double click on an app started it twice.
            ../patches/cosmic-app-library-one-start.patch
          ];
        })));
        cosmic-launcher = patchQuietExit prev.cosmic-launcher;
        cosmic-osk = patchQuietExit prev.cosmic-osk;
        cosmic-notifications = patchQuietExit (prev.cosmic-notifications.overrideAttrs (old: {
          patches = (old.patches or [ ]) ++ [
            ../patches/cosmic-notifications-iliada.patch
            ../patches/cosmic-notifications-panel-wait.patch
            # Messages stay 5 seconds, not 3, and urgent ones until closed.
            ../patches/cosmic-notifications-reading-time.patch
          ];
        }));
        # A sandboxed app's window that does not name itself (Google Chrome's
        # first dialog) gets its app's desktop entry id from the sandbox, so
        # the dock shows the app's icon instead of a blank gear.
        # Patched, so Iliada builds cosmic-comp itself (no cache.nixos.org
        # copy). Its release profile links with fat LTO, which takes many GB
        # of memory and ran CI's runner out of it next to the other builds;
        # thin LTO, as COSMIC Settings and Iliada's own crates use, links in
        # a fraction of the memory and time.
        # Its libcosmic draws the title bars of older (X11) apps, so they get
        # the Mac-style buttons too, and its green button opens full screen
        # when the maximize button is set to. It builds an older libcosmic
        # than the apps, with its own copy of the patch.
        cosmic-comp = patchLibcosmicWith ../patches/libcosmic-window-buttons-comp.patch (prev.cosmic-comp.overrideAttrs (old: {
          patches = (old.patches or [ ]) ++ [
            ../patches/cosmic-comp-sandbox-app-id.patch
            # Mac-style trackpad gestures (off until Settings, Touchpad turns
            # them on): three fingers sideways for workspaces, up for the
            # overview, a pinch for the app library.
            ../patches/cosmic-comp-mac-gestures.patch
            ../patches/cosmic-comp-full-screen-button.patch
            # Mac shortcuts, from the shortcuts' `mac` key (installed below).
            ../patches/cosmic-comp-mac-shortcuts.patch
            # A new style starts the bar and the dock again, and each took
            # the keyboard as it came up: Esc and the shortcuts did nothing
            # until the window was clicked.
            ../patches/cosmic-comp-bar-no-focus.patch
            # Full screen: touching an edge of the screen brings back the bar
            # or the dock that lives there, as on a Mac.
            ../patches/cosmic-comp-full-screen-bars.patch
            # Mac shortcuts: ⌘C, ⌘V, ⌘W... in every app, with the real Ctrl
            # key left alone (Ctrl+C still stops a command in a terminal).
            ../patches/cosmic-comp-mac-app-keys.patch
            # Esc closes an open menu of the bar or the dock.
            ../patches/cosmic-comp-esc-closes-menus.patch
            # No frosted glass without a graphics chip (most virtual
            # machines): slow there, and it crashed the whole desktop while
            # the workspace overview was open.
            ../patches/cosmic-comp-no-glass-without-chip.patch
            # The window in front has coloured buttons, not grey ones, also
            # when the system draws its title bar (Chrome's first windows).
            ../patches/cosmic-comp-title-bar-in-front.patch
            # The magnifier's close button turns it off. It hid its bar for
            # ever and left the screen big.
            ../patches/cosmic-comp-magnifier-off.patch
            # In apps from agora too: Esc leaves full screen, Command W closes
            # a window that has no tabs, and Command Backspace clears up to
            # the start of the line.
            ../patches/cosmic-comp-every-app.patch
            # Without a graphics chip, opening the workspace overview could
            # take the whole desktop down, and every open window with it.
            ../patches/cosmic-comp-software-drawing-crash.patch
            # An app opened from Workspaces fits above the dock.
            ../patches/cosmic-comp-new-window-fits.patch
            # An open menu of the bar is in front of the messages.
            ../patches/cosmic-comp-menus-over-messages.patch
          ];
          env = (old.env or { }) // { CARGO_PROFILE_RELEASE_LTO = "thin"; };
          # On a PC with a graphics chip, GTK 4 apps (Calculator, Text Editor,
          # Celluloid...) crashed as they opened. COSMIC's smithay offers GPU
          # buffer sharing (linux-dmabuf) at version 6, which leaves out the
          # "main device" event; GTK 4.18, Debian's, reads the formats only
          # after it. Version 5 still sends it, and GTK has all it needs.
          postPatch = (old.postPatch or "") + ''
            for f in "$cargoDepsCopy"/smithay-*/src/wayland/dmabuf/mod.rs \
                     "$cargoDepsCopy"/*/smithay-*/src/wayland/dmabuf/mod.rs; do
              [ -f "$f" ] || continue
              chmod u+w "$f"
              substituteInPlace "$f" --replace-fail \
                "let version = if default_feedback.is_some() { 6 } else { 3 };" \
                "let version = if default_feedback.is_some() { 5 } else { 3 };"
              found=1
            done
            [ -n "''${found:-}" ] || { echo "smithay's dmabuf global not found" >&2; exit 1; }
          '';
        }));
        # COSMIC's settings daemon passes the desktop's settings on to Chrome
        # and GTK apps through GNOME's settings: icons, fonts and where the
        # window buttons go (on the left for the Mac-like
        # style). It needs GNOME's settings schemas to write them, and the
        # system has none.
        cosmic-settings-daemon = prev.cosmic-settings-daemon.overrideAttrs (old: {
          patches = (old.patches or [ ]) ++ [ ../patches/cosmic-settings-daemon-mac-buttons.patch ];
          nativeBuildInputs = (old.nativeBuildInputs or [ ]) ++ [ final.makeWrapper ];
          postFixup = (old.postFixup or "") + ''
            wrapProgram $out/bin/cosmic-settings-daemon \
              --prefix XDG_DATA_DIRS : ${final.gsettings-desktop-schemas}/share/gsettings-schemas/${final.gsettings-desktop-schemas.name}
          '';
        });
        # One Settings app: COSMIC Settings shows Iliada's pages (account,
        # privacy, Homer, updates, backup…) among its own. Iliada's source
        # goes next to it (the pages are iliada_settings::panel), and the
        # lock file covers both.
        cosmic-settings = patchLibcosmic (prev.cosmic-settings.overrideAttrs (old: {
          patches = (old.patches or [ ]) ++ [
            ../patches/cosmic-settings-iliada-pages.patch
            # The Touchpad page: Mac-style gestures, with a moving picture of each.
            ../patches/cosmic-settings-mac-gestures.patch
            # Window management: "The maximize button opens full screen".
            ../patches/cosmic-settings-full-screen-button.patch
            # Keyboard shortcuts: Mac shortcuts, and ⌘ as Control in apps.
            ../patches/cosmic-settings-mac-shortcuts.patch
            # The window title: "Desktop - Settings", not "COSMIC Settings".
            ../patches/cosmic-settings-window-title.patch
            # Wallpaper: show the one in use, which is listed through a link.
            ../patches/cosmic-settings-wallpaper-in-use.patch
            # One About page, Iliada's: COSMIC's was there too, under System.
            ../patches/cosmic-settings-one-about.patch
            # One Esc closes the search, not two.
            ../patches/cosmic-settings-esc-closes-search.patch
            # Search finds pages by name ("appearance"), takes words with a
            # space, and says so when there is nothing.
            ../patches/cosmic-settings-search-pages.patch
            # Esc cancels a question, typing stays in it; adding a person.
            ../patches/cosmic-settings-questions-and-users.patch
            # Appearance ticks the accent color in use, also a style's own.
            ../patches/cosmic-settings-accent-in-use.patch
            # The wallpaper in the search results was black until its page was open.
            ../patches/cosmic-settings-search-shows-pages.patch
            # Bluetooth says when the computer has none: "Turn on" did nothing.
            ../patches/cosmic-settings-no-bluetooth.patch
          ];
          postPatch = (old.postPatch or "") + ''
            cp -r ${iliadaSource} iliada
            chmod -R u+w iliada
            cp ${../patches/cosmic-settings-iliada.Cargo.lock} Cargo.lock
            # Words in the accent color keep it (they became black in light mode).
            appearance=cosmic-settings/src/pages/desktop/appearance
            sed -i 's/\bbuilder\.build()/iliada_settings::style::readable(builder.build())/' $appearance/mod.rs $appearance/theme_manager.rs
            [ "$(cat $appearance/mod.rs $appearance/theme_manager.rs | grep -c 'style::readable(builder')" = 3 ]
            # The window title: Settings, not COSMIC Settings.
            sed -i 's/^app = COSMIC Settings/app = Settings/' i18n/en/cosmic_settings.ftl
            sed -i 's/^app = Ρυθμίσεις COSMIC/app = Ρυθμίσεις/' i18n/el/cosmic_settings.ftl
            # The Super key opens Iliada's Search, not a launcher.
            sed -i 's/^    \.launcher = Open Launcher$/    .launcher = Open Search/' i18n/en/cosmic_settings.ftl
            sed -i 's/^    \.launcher = Άνοιγμα γραμμής εκκίνησης$/    .launcher = Άνοιγμα αναζήτησης/' i18n/el/cosmic_settings.ftl
            # The Greek sidebar kept the English name.
            sed -i 's/^bluetooth = Bluetooth$/bluetooth = Μπλουτούθ/' i18n/el/cosmic_settings.ftl
            # Too long for the list on the left once it is chosen (bold).
            sed -i 's/^network-and-wireless = .*/network-and-wireless = Δίκτυο και Wi-Fi/' i18n/el/cosmic_settings.ftl
            # The key by the name that is on it.
            sed -i 's/^super-key = Super key action$/super-key = Windows or ⌘ key/; s/^xdg-entry-window-management-comment = .*/xdg-entry-window-management-comment = What the Windows or ⌘ key opens, window buttons and tiling/' i18n/en/cosmic_settings.ftl
            sed -i 's/^super-key = .*/super-key = Πλήκτρο Windows ή ⌘/' i18n/el/cosmic_settings.ftl
            grep -q '^super-key = Windows' i18n/en/cosmic_settings.ftl
            # Keyboard layouts by their names in the session's language: COSMIC
            # looks for them where NixOS has none.
            from=${final.xkeyboard_config}/share/locale
            [ -e "$from/el/LC_MESSAGES/xkeyboard-config.mo" ]
            sed -i "s|^\( *\)let _ = gettextrs::setlocale(.*|&\n\1let _ = gettextrs::bindtextdomain(\"xkeyboard-config\", \"$from\");\n\1let _ = gettextrs::bind_textdomain_codeset(\"xkeyboard-config\", \"UTF-8\");|" cosmic-settings/src/main.rs
            [ "$(grep -c 'gettextrs::bindtextdomain' cosmic-settings/src/main.rs)" = 1 ]
            # In the order of those names, not of the English ones.
            layouts=cosmic-settings/src/pages/input/keyboard/mod.rs
            sed -i 's/_ => a\.description()\.cmp(b\.description()),/_ => { let shown = |l: \&str| iliada_settings::plain(\&gettextrs::dgettext("xkeyboard-config", l)); shown(a.description()).cmp(\&shown(b.description())) }/; s/^\( *\)desc_a\.cmp(desc_b)$/\1iliada_settings::plain(desc_a).cmp(\&iliada_settings::plain(desc_b))/' $layouts
            [ "$(grep -c 'iliada_settings::plain' $layouts)" = 2 ]
            sh ${../plain-words.sh}
          '';
          cargoDeps = final.rustPlatform.importCargoLock {
            lockFile = ../patches/cosmic-settings-iliada.Cargo.lock;
            outputHashes = import ../git-libraries.nix { inherit lib; } ../patches/cosmic-settings-iliada.Cargo.lock;
          };
          # The Iliada account's backups are compressed with zstd.
          buildInputs = (old.buildInputs or [ ]) ++ [ final.zstd ];
        }));
        # The password box, in plain words ("Authentication Required"), with
        # the reason in the session's language. Esc cancels it.
        cosmic-osd = patchQuietExit (prev.cosmic-osd.overrideAttrs (old: {
          patches = (old.patches or [ ]) ++ [ ../patches/cosmic-osd-language-and-escape.patch ];
          postPatch = (old.postPatch or "") + ''
            words() { # <language> <message> <words>
              grep -q "^$2 = " "i18n/$1/cosmic_osd.ftl"
              sed -i "s/^$2 = .*/$2 = $3/" "i18n/$1/cosmic_osd.ftl"
            }
            words en authentication-required "Enter your password"
            words en authenticate "OK"
            words en invalid-password "That password is not right. Try again."
            words el authentication-required "Δώστε τον κωδικό σας"
            words el authenticate "OK"
            words el invalid-password "Ο κωδικός δεν είναι σωστός. Δοκιμάστε ξανά."
          '';
        }));
        # Every COSMIC app is built with this hook, which points at COSMIC
        # Settings' theme files. Give it the stock COSMIC Settings (same
        # theme files) so the other apps stay byte-identical to nixpkgs and
        # download from its cache, instead of all compiling here.
        libcosmicAppHook = prev.libcosmicAppHook.override {
          targetPackages = prev.targetPackages // { inherit (prev) cosmic-settings; };
        };
        # Document Reader OCR: English, Greek, and a few common languages
        # (every language together is ~1 GB). More can be added later by
        # widening this list. The live ISO leaves the reader out entirely.
        # Its search found the words and showed nothing, Ctrl+F was taken for
        # F, full screen had no way out, and a damaged file was an empty
        # window. (Its libcosmic is older, from before the buttons that stayed
        # lit.)
        cosmic-reader = patchClosedInBetween (patchWindows ((prev.cosmic-reader.override {
          tesseract = final.tesseract.override {
            enableLanguages = [
              "eng"
              "osd"
              "ell"
              "fra"
              "deu"
              "spa"
            ];
          };
        }).overrideAttrs (old: {
          patches = (old.patches or [ ]) ++ [
            ../patches/cosmic-reader-search-and-full-screen.patch
            # The window says which file it shows.
            ../patches/cosmic-reader-file-name.patch
          ];
        })));
        # The login screen shows a picture of its own until someone has signed
        # in once (it shows each person's wallpaper after that): Iliada's
        # default wallpaper instead of COSMIC's nebula, so a new install
        # starts in Iliada's look.
        cosmic-greeter = patchQuietExit (prev.cosmic-greeter.overrideAttrs (old: {
          # With two or more people, the others are named under the password
          # box to pick from, not only behind the people button.
          patches = (old.patches or [ ]) ++ [
            ../patches/cosmic-greeter-people.patch
            ../patches/cosmic-greeter-avatar.patch
            # After a wrong password: still in the box, and a readable message.
            ../patches/cosmic-greeter-try-again.patch
            # "Password" in the box in the person's language.
            ../patches/cosmic-greeter-password-word.patch
            # Esc or a click elsewhere closes a menu.
            ../patches/cosmic-greeter-menus.patch
          ];
          postPatch = (old.postPatch or "") + ''
            # res/background.jpg in 1.11, .png upstream; the image is read by
            # its contents, so a PNG serves under either name.
            ${final.librsvg}/bin/rsvg-convert -w 2560 ${../branding/wallpaper/calm-sea.svg} -o iliada-login.png
            for f in res/background.*; do cp iliada-login.png "$f"; done
            rm iliada-login.png
            # The menu with the people of the computer: its last line wrapped
            # in Greek and was cut off, and stood left of the names.
            substituteInPlace i18n/el/cosmic_greeter.ftl \
              --replace-fail 'enter-user = Εισαγάγετε το όνομα χειροκίνητα...' 'enter-user = Άλλος χρήστης…'
            substituteInPlace src/greeter.rs \
              --replace-fail 'Length::Fixed(240.0)' 'Length::Fixed(280.0)' \
              --replace-fail 'horizontal().width(Length::Fixed(10.0))' 'horizontal().width(Length::Fixed(25.0))'
            ${keyboardNames final "src/common.rs"}
          '';
        }));
      })
    ] ++ lib.optional cfg.quickBuild (_final: prev:
      lib.genAttrs [
        "cosmic-comp"
        "cosmic-settings"
        "cosmic-settings-daemon"
        "cosmic-files"
        "cosmic-edit"
        "cosmic-term"
        "cosmic-player"
        "cosmic-viewer"
        "cosmic-monitor"
        "cosmic-reader"
        "cosmic-applets"
        "cosmic-notifications"
        "cosmic-app-library"
        "cosmic-greeter"
        "xdg-desktop-portal-cosmic"
      ] (name: quick prev.${name}));
    services.desktopManager.cosmic.enable = true;
    # Apps come only as .app bundles: agora replaces COSMIC Store
    # (which installs Flatpaks and system packages). Iliada's Setup Assistant
    # replaces COSMIC's first-login wizard.
    environment.cosmic.excludePackages = [ pkgs.cosmic-store ]
      ++ lib.optional (pkgs ? cosmic-initial-setup) pkgs.cosmic-initial-setup;
    environment.etc."xdg/autostart/org.iliada.Setup.desktop" = lib.mkIf cfg.setupAssistant {
      source = ../../apps/iliada-settings/res/org.iliada.Setup-autostart.desktop;
    };
    # The search overlay waits, hidden, from login, so Super only has to
    # show it (iliada-search starts it if it is not running).
    environment.etc."xdg/autostart/org.iliada.SearchOverlay.desktop".source =
      ../../apps/iliada-search-overlay/res/org.iliada.SearchOverlay-autostart.desktop;
    # The Notification Center's panel waits, hidden, from login, so Super+N
    # and the clock in the top bar only have to show it.
    environment.etc."xdg/autostart/org.iliada.NotificationCenter.desktop".source =
      ../../apps/iliada-notification-center/res/org.iliada.NotificationCenter-autostart.desktop;
    # The notification service (ADR 0010): every app's notifications, the
    # Notification Center's history, Do Not Disturb and the per-app rules.
    # Started by the bus the first time an app sends a notification.
    systemd.user.services.iliada-notifyd = {
      description = "Iliada notifications: the Notification Center and Do Not Disturb";
      # People only, not the sign-in screen's own user.
      unitConfig.ConditionUser = "!@system";
      wantedBy = [ "default.target" ];
      # pw-play plays notification sounds.
      path = [ pkgs.pipewire ];
      environment.ILIADA_NOTIFICATION_SOUND = "${pkgs.sound-theme-freedesktop}/share/sounds/freedesktop/stereo/message.oga";
      environment.XDG_DATA_DIRS = "%h/.local/share:/etc/profiles/per-user/%u/share:/run/current-system/sw/share";
      serviceConfig = {
        Type = "dbus";
        BusName = "org.freedesktop.Notifications";
        ExecStart = "${config.iliada.package}/bin/iliada-notifyd";
        Restart = "on-failure";
        RestartSec = 2;
      };
    };
    services.dbus.packages = [
      (pkgs.writeTextDir "share/dbus-1/services/org.freedesktop.Notifications.service" ''
        [D-BUS Service]
        Name=org.freedesktop.Notifications
        Exec=${config.iliada.package}/bin/iliada-notifyd
        SystemdService=iliada-notifyd.service
      '')
    ];
    # The search service: the home folder's index, in memory, kept current,
    # and clipboard history (data-control, which sandboxed apps are refused).
    systemd.user.services.iliada-searchd = {
      description = "Iliada search: the index of apps, files, settings and clipboard history";
      # People only, not the sign-in screen's own user.
      unitConfig.ConditionUser = "!@system";
      # With the desktop, not at sign-in: only then does it know which
      # display to use (the clipboard, open windows, typing).
      wantedBy = [ "graphical-session.target" ];
      partOf = [ "graphical-session.target" ];
      after = [ "graphical-session.target" ];
      # Desktop entries are found as in the session (systemd's user
      # manager has no XDG_DATA_DIRS of its own).
      environment.XDG_DATA_DIRS = "%h/.local/share:%h/.nix-profile/share:/etc/profiles/per-user/%u/share:/run/current-system/sw/share:/var/lib/iliada-desktop";
      environment.LANG = config.i18n.defaultLocale;
      environment.LC_MESSAGES = config.i18n.defaultLocale;
      # curl: today's exchange rates ("100 usd in eur").
      path = [
        pkgs.xdg-utils
        pkgs.wl-clipboard
        pkgs.wtype
        pkgs.lswt
        pkgs.poppler-utils
        pkgs.curl
        # iliada-control lists the contacts.
        config.iliada.package
      ];
      serviceConfig = {
        ExecStart = "${config.iliada.package}/bin/iliada-searchd";
        Restart = "on-failure";
        RestartSec = 2;
        # Indexing never competes with what you do for the disk.
        IOSchedulingClass = "idle";
      };
    };
    # Phone link: the clipboard shared with phones running KDE Connect.
    # Nothing is sent to a phone until the person pairs it in Settings.
    systemd.user.services.iliada-phoned = {
      description = "Iliada phone link: the clipboard shared with your phone";
      # People only, not the sign-in screen's own user.
      unitConfig.ConditionUser = "!@system";
      # With the desktop, which it needs (see iliada-searchd).
      wantedBy = [ "graphical-session.target" ];
      partOf = [ "graphical-session.target" ];
      after = [ "graphical-session.target" ];
      # wl-copy puts what a phone copied in the clipboard;
      # notify-send asks about pairing requests; its button opens Settings.
      path = [ pkgs.wl-clipboard pkgs.libnotify "/run/current-system/sw" ];
      serviceConfig = {
        ExecStart = "${config.iliada.package}/bin/iliada-phoned";
        Restart = "on-failure";
        RestartSec = 5;
      };
    };
    # KDE Connect's ports: phones find this computer (UDP) and connect (TCP).
    networking.firewall.allowedTCPPortRanges = [ { from = 1714; to = 1764; } ];
    networking.firewall.allowedUDPPortRanges = [ { from = 1714; to = 1764; } ];
    # Homer's control of other apps: a private socket, a banner, a stop key.
    systemd.user.services.iliada-control = {
      description = "Homer's control of other apps";
      # People only, not the sign-in screen's own user.
      unitConfig.ConditionUser = "!@system";
      # With the desktop, which it needs (see iliada-searchd).
      wantedBy = [ "graphical-session.target" ];
      partOf = [ "graphical-session.target" ];
      after = [ "graphical-session.target" ];
      # Accessibility, Chrome and the desktop portal all need the session's
      # usual tools and sockets.
      # iliada-run starts apps; wtype types; lswt lists windows; grim sees the screen.
      path = [
        pkgs.xdg-dbus-proxy
        pkgs.xdg-utils
        pkgs.libnotify
        pkgs.grim
        pkgs.wtype
        pkgs.lswt
        config.iliada.package
        "/run/current-system/sw"
      ];
      serviceConfig = {
        ExecStart = "${config.iliada.package}/bin/iliada-control serve";
        Restart = "on-failure";
        RestartSec = 2;
      };
    };
    environment.systemPackages = [
      # Notifications from scripts and the Setup Assistant's background installs.
      pkgs.libnotify
      # Clipboard history (Super+V) and Homer's typing and window list.
      pkgs.wl-clipboard
      pkgs.wtype
      pkgs.lswt
      pkgs.grim
      pkgs.poppler-utils
      # Filtered accessibility bus for sandboxed apps (Homer's app control).
      pkgs.xdg-dbus-proxy
      # agora, Iliada Settings and the Setup Assistant.
      desktopApps
      wallpaper
      stylePreviews
      screenshot
      # Iliada's desktop defaults (users can still change them): Applications
      # in the Files sidebar; agora in the dock; the Iliad look.
      # hiPrio: they replace COSMIC's own defaults for the same settings.
      (lib.hiPrio (pkgs.runCommand "iliada-cosmic-defaults" {
        nativeBuildInputs = [ pkgs.librsvg ];
      } ''
        # COSMIC's own defaults for the top bar and dock (nixpkgs installs
        # only the cosmic-panel program, so without them the panel falls back
        # to built-in settings and ignores Iliada's).
        mkdir -p $out/share/cosmic
        cp -r ${pkgs.cosmic-panel.src}/data/default_schema/. $out/share/cosmic/
        chmod -R u+w $out/share/cosmic
        # The default style (iliada_settings::style): Mac-like, with dark
        # mode, window buttons on the left, a top bar and dock of frosted
        # glass (the Notification Center at the right end of the bar, in
        # place of COSMIC's clock in the middle), and the Dunes wallpaper.
        # People pick other styles in Settings → Style.
        ${desktopApps}/bin/iliada-theme $out/share ${wallpaper}/share/backgrounds
        files=$out/share/cosmic/com.system76.CosmicFiles/v1
        dock=$out/share/cosmic/com.system76.CosmicAppList/v1
        mkdir -p $files $dock
        cat > $files/favorites <<'EOF'
        [
            Home,
            Path("/Applications"),
            Documents,
            Downloads,
            Music,
            Pictures,
            Videos,
        ]
        EOF
        # Open and Save windows without the details panel (kinds of file,
        # who may read them); their menu still has it.
        echo '(show_details: false)' > $files/dialog
        apps=$out/share/applications
        mkdir -p $apps
        # COSMIC's apps by plain names ("Files", not "COSMIC Files"), and
        # Iliada's icons for them (nix/branding/cosmic-icons). COSMIC's apps
        # ship their icon as an SVG in every hicolor size folder
        # (16x16/apps/com.system76.CosmicFiles.svg ...), and an SVG there is
        # found before a PNG of the same name, so Iliada's icon goes in under
        # the very same file names (hiPrio wins the clash), plus a PNG for
        # toolkits that want one. One Settings app: COSMIC Settings, which
        # shows Iliada's pages among its own, is "Settings".
        rename() {
          [ -f "$1" ] || return 0
          # The app's own name in English ($2) and Greek ($3), and a few
          # plain words about it ($4, $5; Search shows them) in place of
          # COSMIC's ("... for the COSMIC desktop"). Its actions (New
          # Window…) keep theirs.
          awk -v name="$2" -v el="$3" -v about="$4" -v aboutel="$5" '
            /^\[/ { main = ($0 == "[Desktop Entry]") }
            main && /^(Name|Comment|GenericName)(\[|=)/ && !/^Name=/ { next }
            main && /^Name=/ {
              print "Name=" name; print "Name[el]=" el
              print "Comment=" about; print "Comment[el]=" aboutel
              next
            }
            { print }
          ' "$1" > $apps/$(basename "$1")
        }
        ${lib.concatMapStrings ({ pkg, id, name, el, about, aboutEl }: ''
          rename ${pkg}/share/applications/${id}.desktop "${name}" "${el}" "${about}" "${aboutEl}"
        '') renamedApps}
        # "Manage Printing" opens the web page of CUPS: Settings has a page
        # for printers.
        printf '[Desktop Entry]\nType=Application\nName=Manage Printing\nExec=true\nNoDisplay=true\n' > $apps/cups.desktop
        # Settings opens once (the dock then offers no New Window).
        settings=$apps/com.system76.CosmicSettings.desktop
        if [ -f "$settings" ] && ! grep -q '^SingleMainWindow=' "$settings"; then
          sed -i '/^\[Desktop Entry\]$/a SingleMainWindow=true' "$settings"
        fi
        # Media Player plays music, but only said so for videos: a song in
        # Files opened nothing.
        player=$apps/com.system76.CosmicPlayer.desktop
        if [ -f "$player" ] && ! grep -q '^MimeType=.*audio/mpeg' "$player"; then
          sed -i '/^MimeType=/ s#;*$#;audio/mpeg;audio/mp4;audio/x-m4a;audio/aac;audio/ogg;audio/x-vorbis+ogg;audio/x-opus+ogg;audio/flac;audio/x-flac;audio/wav;audio/x-wav;audio/vnd.wave;audio/webm;audio/x-ms-wma;audio/x-aiff;audio/x-matroska;#' "$player"
          grep -q '^MimeType=.*audio/mpeg' "$player"
        fi
        # xdg-open (Search, Homer) knows a file by one exact name of its
        # kind. Files also tries the kinds it is a sort of, so a note in
        # Markdown opened there and nowhere else.
        editor=$apps/com.system76.CosmicEdit.desktop
        if [ -f "$editor" ]; then
          sed -i '/^MimeType=/ s#;*$#;text/markdown;text/x-log;text/x-shellscript;text/x-python;application/toml;application/yaml;#' "$editor"
        fi
        if [ -f "$player" ]; then sed -i '/^MimeType=/ s#;*$#;audio/x-m4b;#' "$player"; fi
        # Kinds get new names (video/x-matroska is video/matroska now), and
        # the apps still say the old ones.
        for entry in $apps/*.desktop; do
          awk '
            NR == FNR { now[$1] = $2; next }
            /^MimeType=/ {
              n = split(substr($0, 10), kinds, ";"); out = ""
              for (i = 1; i <= n; i++) {
                if (kinds[i] != "" && !seen[kinds[i]]++) out = out kinds[i] ";"
                k = now[kinds[i]]
                if (k != "" && !seen[k]++) out = out k ";"
              }
              $0 = "MimeType=" out
            }
            { print }
          ' ${pkgs.shared-mime-info}/share/mime/aliases "$entry" > entry.new
          cat entry.new > "$entry"
        done
        for icon in ${../branding/cosmic-icons}/*.svg; do
          id=$(basename "$icon" .svg)
          install -Dm644 "$icon" $out/share/icons/hicolor/scalable/apps/$id.svg
          for sz in 16 24 32 48 64 128 256 512; do
            mkdir -p $out/share/icons/hicolor/''${sz}x''${sz}/apps
            install -m644 "$icon" $out/share/icons/hicolor/''${sz}x''${sz}/apps/$id.svg
            rsvg-convert -w $sz -h $sz "$icon" \
              -o $out/share/icons/hicolor/''${sz}x''${sz}/apps/$id.png
          done
        done
        # Chrome and other apps from their makers are offered before they are
        # installed, and the catalog has no icon for them. Their logos on the
        # tile every icon has, so agora and Welcome show them.
        for icon in ${../branding/maker-icons}/*.svg; do
          id=$(basename "$icon" .svg)
          install -Dm644 "$icon" $out/share/icons/hicolor/scalable/apps/$id.svg
          for sz in 16 24 32 48 64 128 256 512; do
            mkdir -p $out/share/icons/hicolor/''${sz}x''${sz}/apps
            rsvg-convert -w $sz -h $sz "$icon" \
              -o $out/share/icons/hicolor/''${sz}x''${sz}/apps/$id.png
          done
        done
        # The screenshot permission dialog asks for applets-screenshooter-symbolic.
        # COSMIC's icon lookup does not follow Pop on to Adwaita, where that
        # camera lives, so it falls back to Pop's filled frame and paints it
        # as a blank square. Give the name COSMIC's own camera.
        camera=${pkgs.cosmic-icons}/share/icons/Cosmic/scalable/apps/accessories-screenshot-symbolic.svg
        install -Dm644 "$camera" $out/share/icons/hicolor/symbolic/apps/applets-screenshooter-symbolic.svg
        install -Dm644 "$camera" $out/share/icons/hicolor/scalable/apps/applets-screenshooter-symbolic.svg
        # Tools for the terminal and for Linux experts stay out of the app
        # library (they still run from a terminal).
        for id in htop btop nixos-manual qt5ct qt6ct gvim vim nm-connection-editor; do
          printf '[Desktop Entry]\nType=Application\nName=%s\nExec=true\nNoDisplay=true\n' $id > $apps/$id.desktop
        done
        # Applications shows every app on its first page. COSMIC puts many
        # away in Office, System and Utilities groups, so an app just
        # installed seemed to be missing. Groups people make are theirs.
        library=$out/share/cosmic/com.system76.CosmicAppLibrary/v1
        mkdir -p $library
        echo '[]' > $library/groups
        cat > $dock/favorites <<'EOF'
        [
            "com.system76.CosmicFiles",
            "org.iliada.Agora",
            "org.iliada.Assistant",
            "com.system76.CosmicSettings",
            "com.system76.CosmicEdit",
        ]
        EOF
        # Iliada's search (Spotlight for Iliada) in place of COSMIC's
        # launcher: Super shows it, Super+O asks Homer, Super+V is the
        # clipboard history, Super+Escape stops Homer in an app, or else locks the screen. Tiling's "toggle orientation" moves from Super+O to
        # Super+Shift+O. Alt+Space still opens Homer's quick panel
        # (Super+Space stays the keyboard-layout switch). Super+N opens the
        # Notification Center, Super+Shift+N switches Do Not Disturb, Print
        # takes a screenshot (iliada-screenshot). The dock's Search
        # button runs the launcher's desktop entry, replaced below.
        # Super and Super+/ are COSMIC's own shortcuts for its launcher, so
        # Settings, Window management can show and change what Super does.
        keys=$out/share/cosmic/com.system76.CosmicSettings.Shortcuts/v1
        mkdir -p $keys
        sed 's/^    Launcher: "cosmic-launcher",$/    Launcher: "iliada-search",/' \
          ${pkgs.cosmic-settings-daemon}/share/cosmic/com.system76.CosmicSettings.Shortcuts/v1/system_actions \
          > $keys/system_actions
        grep -q 'Launcher: "iliada-search"' $keys/system_actions
        cat > $keys/custom <<'EOF'
        {
            (modifiers: [Super], key: "o"): Spawn("iliada-search homer"),
            (modifiers: [Super, Shift], key: "o"): ToggleOrientation,
            (modifiers: [Super], key: "v"): Spawn("iliada-search clipboard"),
            (modifiers: [Super], key: "Escape"): Spawn("iliada-control stop-or-lock"),
            (modifiers: [Alt], key: "space"): Spawn("iliada-ask"),
            (modifiers: [Super], key: "n"): Spawn("iliada-notification-center toggle"),
            (modifiers: [Super, Shift], key: "n"): Spawn("iliada dnd toggle"),
            (modifiers: [], key: "Print"): Spawn("iliada-screenshot --choose"),
        }
        EOF
        # Mac shortcuts (Settings, Keyboard, Keyboard shortcuts; off until
        # turned on): the compositor puts these over COSMIC's defaults, and
        # the person's own shortcuts still win. COSMIC's shortcuts on ⌘ with a
        # letter, digit or arrow make room: ⌘C, ⌘N, ⌘W and so on go to the
        # app (cosmic-comp-mac-app-keys.patch). Written with Super as the ⌘
        # key; when the ⌘ and Ctrl keys are swapped, the compositor swaps
        # them here too, so they stay on the same keys.
        cat > $keys/mac <<'EOF'
        {
            (modifiers: [Super], key: "space"): Spawn("iliada-search"),
            (modifiers: [Ctrl], key: "space"): System(InputSourceSwitch),
            (modifiers: [Super], key: "Tab"): System(WindowSwitcher),
            (modifiers: [Super, Shift], key: "Tab"): System(WindowSwitcherPrevious),
            (modifiers: [Super], key: "m"): Minimize,
            (modifiers: [Super], key: "h"): Minimize,
            (modifiers: [Super, Ctrl], key: "f"): Fullscreen,
            (modifiers: [Super, Shift], key: "3"): Spawn("iliada-screenshot"),
            (modifiers: [Super, Shift], key: "4"): Spawn("iliada-screenshot --choose"),
            (modifiers: [Super, Shift], key: "5"): Spawn("iliada-screenshot --choose"),
            (modifiers: [Super, Ctrl], key: "q"): System(LockScreen),
            (modifiers: [Super, Shift], key: "q"): System(LogOut),
            (modifiers: [Super, Alt], key: "Escape"): Close,
            (modifiers: [Super], key: "q"): Close,
            (modifiers: [Super, Ctrl], key: "n"): Spawn("iliada-notification-center toggle"),
            (modifiers: [Super, Shift], key: "v"): Spawn("iliada-search clipboard"),
            (modifiers: [Super, Alt], key: "equal"): ZoomIn,
            (modifiers: [Super, Alt], key: "minus"): ZoomOut,
            (modifiers: [], key: "F3"): System(WorkspaceOverview),
            (modifiers: [Ctrl], key: "Up"): System(WorkspaceOverview),
            (modifiers: [Ctrl], key: "Left"): PreviousWorkspace,
            (modifiers: [Ctrl], key: "Right"): NextWorkspace,
        }
        EOF
        install -m644 ${../../apps/iliada-search-overlay/res/com.system76.CosmicLauncher.desktop} \
          $apps/com.system76.CosmicLauncher.desktop
      ''))
      # What the desktop's settings are called, lent to every app: many come
      # without it and would stay white on a dark desktop (iliada-sandbox).
      (pkgs.runCommand "iliada-app-schemas" { } ''
        install -Dm644 -t $out/share/iliada/app-schemas \
          ${pkgs.gsettings-desktop-schemas}/share/gsettings-schemas/*/glib-2.0/schemas/gschemas.compiled
      '')
    ];
    # Settings → Style's pictures (/run/current-system/sw/share/iliada/styles).
    environment.pathsToLink = [ "/share/iliada" ];
    # Dark mode by default for GTK apps that do not follow COSMIC yet.
    # These files apply only when the person has no settings of their own.
    # Someone who picks Light in Appearance: COSMIC sets
    # org.gnome.desktop.interface color-scheme to prefer-light, which GTK 4,
    # libadwaita and the portal follow.
    # The folders a new account starts with. xdg-user-dirs also makes
    # Projects, which a Mac does not have; this list leaves it out.
    # Templates stays: Files offers its contents under New document.
    environment.etc."xdg/user-dirs.defaults".text = ''
      DESKTOP=Desktop
      DOWNLOAD=Downloads
      TEMPLATES=Templates
      PUBLICSHARE=Public
      DOCUMENTS=Documents
      MUSIC=Music
      PICTURES=Pictures
      VIDEOS=Videos
    '';
    environment.etc."xdg/gtk-3.0/settings.ini".text = ''
      [Settings]
      gtk-application-prefer-dark-theme=true
    '';
    environment.etc."xdg/gtk-4.0/settings.ini".text = ''
      [Settings]
      gtk-application-prefer-dark-theme=true
    '';
    programs.dconf.enable = true;
    programs.dconf.profiles.user.databases = [
      {
        settings."org/gnome/desktop/interface" = {
          color-scheme = "prefer-dark";
        };
      }
    ];
    # COSMIC's apps read the built-in fallback theme before the system
    # defaults above, so each person gets Iliada's style (colours and frosted
    # glass) in their own settings at login. A theme the person changed in
    # Appearance is theirs and stays; one still as Iliada left it follows
    # Iliada's (a newer Iliada can refresh its look). Dark mode is copied
    # only when they have no Mode setting yet, so a saved choice stays.
    # The desktop portal decides at start which of its parts it offers. It
    # offered no screenshots (Print Screen, ⌘⇧3) when it started before
    # COSMIC's portal was on the bus, so it waits for it.
    systemd.user.services.xdg-desktop-portal = {
      wants = [ "org.freedesktop.impl.portal.desktop.cosmic.service" ];
      after = [ "org.freedesktop.impl.portal.desktop.cosmic.service" ];
    };
    # Something asks for the portal before the desktop is up, and COSMIC's
    # crashed without a screen, taking the portal with it (no file dialogs
    # or dark mode for apps, for minutes). It waits until there is one.
    # On a slow computer its first start took longer than the usual 90
    # seconds. It was stopped, and dialogs stayed away until the next sign-in.
    systemd.user.services."org.freedesktop.impl.portal.desktop.cosmic".serviceConfig.TimeoutStartSec = "5min";
    systemd.user.services."org.freedesktop.impl.portal.desktop.cosmic".serviceConfig.ExecStartPre =
      pkgs.writeShellScript "wait-for-the-desktop" ''
        for _ in $(${pkgs.coreutils}/bin/seq 100); do
          ${pkgs.systemd}/bin/systemctl --user show-environment | ${pkgs.gnugrep}/bin/grep -q '^WAYLAND_DISPLAY=' && exit 0
          ${pkgs.coreutils}/bin/sleep 0.2
        done
      '';
    # ⌘⇧3 (Mac shortcuts) takes a picture of the whole screen at once, so the
    # portal would ask whether "apps" may take screenshots. Programs that
    # are part of the system may, as a Mac's own keys do; apps from agora
    # run sandboxed with no session bus, so they never reach the portal. An
    # answer already stored (from the portal's question) stays.
    systemd.user.services.iliada-screenshot-permission = {
      description = "Let the system's screenshot keys take a picture without asking";
      wantedBy = [ "graphical-session.target" ];
      partOf = [ "graphical-session.target" ];
      path = [ pkgs.systemd ];
      serviceConfig = {
        Type = "oneshot";
        # An update waits for it: never for ever.
        TimeoutStartSec = "2min";
      };
      script = ''
        store="org.freedesktop.impl.portal.PermissionStore /org/freedesktop/impl/portal/PermissionStore org.freedesktop.impl.portal.PermissionStore"
        if ! busctl --user call $store Lookup ss screenshot screenshot 2>/dev/null | grep -q '""'; then
          busctl --user call $store SetPermission sbssas screenshot true screenshot "" 1 yes
        fi
      '';
    };
    systemd.user.services.iliada-look = {
      description = "Iliada's look: its style's theme";
      wantedBy = [ "default.target" ];
      path = [ pkgs.diffutils pkgs.gawk pkgs.gnugrep pkgs.gnused ];
      serviceConfig = {
        Type = "oneshot";
        # An update waits for it: never for ever.
        TimeoutStartSec = "5min";
      };
      environment.ILIADA_THEME_IDS = themeIds;
      script = builtins.readFile ./look.sh;
    };
    # The icons for dark or light mode, whoever changes it (Settings, Homer,
    # Search, the sunset): black tiles must not stay behind in light mode.
    systemd.user.services.iliada-icons = {
      description = "The icons for dark or light mode";
      wantedBy = [ "default.target" ];
      after = [ "iliada-look.service" ];
      serviceConfig = {
        Type = "oneshot";
        ExecStart = "${desktopApps}/bin/iliada-theme --icons";
        # An update waits for it: never for ever.
        TimeoutStartSec = "1min";
      };
      # Several changes in a row are no fault: systemd would stop watching.
      unitConfig.StartLimitIntervalSec = 0;
    };
    # Apps find an icon theme only if its folder was there when they started,
    # so the ones for icons in one colour are there from the start.
    systemd.user.tmpfiles.rules = map (theme: "d %h/.local/share/icons/IliadaOne${theme}/scalable/apps 0755 - - -")
      (lib.stringToCharacters "ABCDEFGHIJKLMNOP");
    systemd.user.paths.iliada-icons = {
      description = "Dark or light mode, the accent colour or the apps change";
      wantedBy = [ "default.target" ];
      pathConfig.PathChanged = [
        "%h/.config/cosmic/com.system76.CosmicTheme.Mode/v1/is_dark"
        # Icons in one colour can have the accent colour, and a new app's icon
        # gets it too.
        "%h/.config/cosmic/com.system76.CosmicTheme.Dark/v2/accent"
        "/var/lib/iliada-desktop/icons/IliadaDark/scalable/apps"
      ];
    };
    services.displayManager.cosmic-greeter.enable = true;
    # Its helper reads each person's theme; for someone who never signed in
    # that is the system's defaults (the Iliad theme), which it finds only
    # through XDG_DATA_DIRS (a system service has none).
    systemd.services.cosmic-greeter-daemon.environment.XDG_DATA_DIRS = "/run/current-system/sw/share";
    # "idle" (NixOS's choice) waits up to 5 more seconds while anything else
    # is still starting, such as a slow network: the sign-in screen must not.
    systemd.services.greetd.serviceConfig.Type = lib.mkForce "simple";
    services.displayManager.autoLogin = lib.mkIf (cfg.autoLoginUser != null) {
      enable = true;
      user = cfg.autoLoginUser;
    };
    hardware.graphics.enable = true;
    # Desktop apps reach portals; the Iliada broker will back these in Phase 2.
    xdg.portal.enable = true;
  };
}
