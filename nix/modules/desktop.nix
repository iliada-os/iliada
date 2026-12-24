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
      mkdir -p "$dir"
      path=$(cosmic-screenshot --interactive="$interactive" --notify=false --save-dir "$dir") || exit 0
      # Nothing saved: cancelled, or copied to the clipboard instead.
      if [ -z "$path" ] || [ ! -e "$path" ]; then exit 0; fi
      case "''${LANG:-}" in
        el*) app="Στιγμιότυπο οθόνης"; saved="Αποθηκεύτηκε στις Εικόνες"; open="Άνοιγμα" ;;
        *) app="Screenshot"; saved="Saved in Pictures"; open="Open" ;;
      esac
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
    preview mac $w/dunes.png '#1E1E1EF2' '#0A84FF' dock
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
        patchLibcosmic = patchLibcosmicWith ../patches/libcosmic-window-buttons.patch;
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
          patches = (old.patches or [ ]) ++ [ ../patches/cosmic-files-app-bundles.patch ];
        })));
        # A new document is offered a name to save it under.
        cosmic-edit = patchLibcosmic (plainName "" (prev.cosmic-edit.overrideAttrs (old: {
          postPatch = (old.postPatch or "") + ''
            substituteInPlace src/main.rs --replace-fail \
              'None => (String::new(), None),' \
              'None => (format!("{}.txt", fl!("new-document")), None),'
          '';
        })));
        cosmic-term = patchLibcosmic (plainName "" prev.cosmic-term);
        cosmic-player = patchLibcosmic (plainName "" prev.cosmic-player);
        cosmic-viewer = patchLibcosmic (plainName "s/COSMIC Viewer/Photos/; s/την Προβολή εικόνων COSMIC/τις Φωτογραφίες/; s/Προβολή εικόνων COSMIC/Φωτογραφίες/;" prev.cosmic-viewer);
        cosmic-monitor = patchLibcosmic (plainName "s/COSMIC Monitor/System Monitor/; s/Εποπτεία COSMIC/Εποπτεία συστήματος/;" prev.cosmic-monitor);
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
          ];
        });
        # Opening the workspace overview again just after closing it crashed
        # it: a picture still on its way from the first time was used in the
        # second.
        cosmic-workspaces-epoch = prev.cosmic-workspaces-epoch.overrideAttrs (old: {
          patches = (old.patches or [ ]) ++ [ ../patches/cosmic-workspaces-old-frames.patch ];
        });
        cosmic-applets = prev.cosmic-applets.overrideAttrs (old: {
          patches = (old.patches or [ ]) ++ [
            ../patches/cosmic-app-list-new-apps.patch
            # The dock's menus: another icon's opens at the first click, they
            # close once something is chosen, and an app that has only one
            # window does not offer a new one. Open and Save windows and the
            # system's questions get no icon of their own.
            ../patches/cosmic-app-list-one-menu.patch
            # As on a Mac, the top bar shows the keyboard layout ("us") only
            # when there is more than one to switch between.
            ../patches/cosmic-applets-input-sources-one-layout.patch
            # Search and Applications asked the theme for a 24 px icon, then
            # the dock drew it at 48, so those two looked soft.
            ../patches/cosmic-panel-button-icon-size.patch
            # Search in the top bar is a magnifier, as on a Mac.
            ../patches/cosmic-applets-search-icon.patch
          ];
          # The dock's menu in a Mac's words: Open, not Run, and Keep in
          # Dock, not Pin to app tray.
          postPatch = (old.postPatch or "") + ''
            substituteInPlace cosmic-app-list/i18n/en/cosmic_app_list.ftl \
              --replace-fail "pin = Pin to app tray" "pin = Keep in Dock" \
              --replace-fail "run = Run" "run = Open" \
              --replace-fail "run-on = Run on" "run-on = Open on"
            substituteInPlace cosmic-app-list/i18n/el/cosmic_app_list.ftl \
              --replace-fail "pin = Καρφίτσωμα στην περιοχή εφαρμογών" "pin = Διατήρηση στο Dock" \
              --replace-fail "run = Εκτέλεση" "run = Άνοιγμα" \
              --replace-fail "run-on = Εκτέλεση με" "run-on = Άνοιγμα με"
          '';
        });
        cosmic-notifications = prev.cosmic-notifications.overrideAttrs (old: {
          patches = (old.patches or [ ]) ++ [
            ../patches/cosmic-notifications-iliada.patch
            ../patches/cosmic-notifications-panel-wait.patch
          ];
        });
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
          ];
          postPatch = (old.postPatch or "") + ''
            cp -r ${iliadaSource} iliada
            chmod -R u+w iliada
            cp ${../patches/cosmic-settings-iliada.Cargo.lock} Cargo.lock
            # The window title: Settings, not COSMIC Settings.
            sed -i 's/^app = COSMIC Settings/app = Settings/' i18n/en/cosmic_settings.ftl
            sed -i 's/^app = Ρυθμίσεις COSMIC/app = Ρυθμίσεις/' i18n/el/cosmic_settings.ftl
            # The Super key opens Iliada's Search, not a launcher.
            sed -i 's/^    \.launcher = Open Launcher$/    .launcher = Open Search/' i18n/en/cosmic_settings.ftl
            sed -i 's/^    \.launcher = Άνοιγμα γραμμής εκκίνησης$/    .launcher = Άνοιγμα αναζήτησης/' i18n/el/cosmic_settings.ftl
            # The Greek sidebar kept the English name.
            sed -i 's/^bluetooth = Bluetooth$/bluetooth = Μπλουτούθ/' i18n/el/cosmic_settings.ftl
            sh ${../plain-words.sh}
          '';
          cargoDeps = final.rustPlatform.importCargoLock {
            lockFile = ../patches/cosmic-settings-iliada.Cargo.lock;
            outputHashes = import ../git-libraries.nix { inherit lib; } ../patches/cosmic-settings-iliada.Cargo.lock;
          };
          # The Iliada account's backups are compressed with zstd.
          buildInputs = (old.buildInputs or [ ]) ++ [ final.zstd ];
        }));
        # The password box, in plain words ("Authentication Required").
        cosmic-osd = prev.cosmic-osd.overrideAttrs (old: {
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
        });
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
        cosmic-reader = patchLibcosmic (prev.cosmic-reader.override {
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
        });
        # The login screen shows a picture of its own until someone has signed
        # in once (it shows each person's wallpaper after that): Iliada's
        # default wallpaper instead of COSMIC's nebula, so a new install
        # starts in Iliada's look.
        cosmic-greeter = prev.cosmic-greeter.overrideAttrs (old: {
          # With two or more people, the others are named under the password
          # box to pick from, not only behind the people button.
          patches = (old.patches or [ ]) ++ [
            ../patches/cosmic-greeter-people.patch
            ../patches/cosmic-greeter-avatar.patch
          ];
          postPatch = (old.postPatch or "") + ''
            # res/background.jpg in 1.11, .png upstream; the image is read by
            # its contents, so a PNG serves under either name.
            ${final.librsvg}/bin/rsvg-convert -w 2560 ${../branding/wallpaper/calm-sea.svg} -o iliada-login.png
            for f in res/background.*; do cp iliada-login.png "$f"; done
            rm iliada-login.png
          '';
        });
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
      path = [ pkgs.xdg-utils pkgs.wl-clipboard pkgs.wtype pkgs.lswt pkgs.poppler-utils pkgs.curl ];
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
        # Settings opens once (the dock then offers no New Window).
        settings=$apps/com.system76.CosmicSettings.desktop
        if [ -f "$settings" ] && ! grep -q '^SingleMainWindow=' "$settings"; then
          sed -i '/^\[Desktop Entry\]$/a SingleMainWindow=true' "$settings"
        fi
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
        # Chrome is offered before it is installed, and the catalog has no
        # icon for it. Google's logo, so agora and Welcome show Chrome.
        chrome=${../branding/google-chrome.svg}
        install -Dm644 "$chrome" $out/share/icons/hicolor/scalable/apps/google-chrome.svg
        for sz in 16 24 32 48 64 128 256 512; do
          mkdir -p $out/share/icons/hicolor/''${sz}x''${sz}/apps
          rsvg-convert -w $sz -h $sz "$chrome" \
            -o $out/share/icons/hicolor/''${sz}x''${sz}/apps/google-chrome.png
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
        # clipboard history, Super+Escape stops Homer in an app. Tiling's "toggle orientation" moves from Super+O to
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
            (modifiers: [Super], key: "Escape"): Spawn("iliada-control stop"),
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
      path = [ pkgs.diffutils pkgs.gawk ];
      serviceConfig = {
        Type = "oneshot";
        # An update waits for it: never for ever.
        TimeoutStartSec = "2min";
      };
      script = ''
        base=''${XDG_CONFIG_HOME:-$HOME/.config}/cosmic
        sys=/run/current-system/sw/share/cosmic
        saved=''${XDG_STATE_HOME:-$HOME/.local/state}/iliada/look
        new_person=false
        [ -e "$saved" ] || new_person=true
        # Write each theme key the way cosmic-config does, so the running
        # panel never sees an empty folder. Deleting the live theme and
        # copying it back made the panel log a theme read error.
        put_theme_key() {
          mkdir -p "$2/.atomicwrite-iliada"
          cp -L "$1" "$2/.atomicwrite-iliada/$(basename "$1")"
          chmod u+w "$2/.atomicwrite-iliada/$(basename "$1")"
          mv "$2/.atomicwrite-iliada/$(basename "$1")" "$2/$(basename "$1")"
        }
        # Someone who picked a style keeps it: only the default style's own
        # theme follows a newer Iliada. (Their theme can be the same as the
        # one saved here, if it was the default when they picked it.)
        style=$(tr -d '"[:space:]' < "$base/org.iliada.Style/v1/style" 2>/dev/null || true)
        follows=true
        case "$style" in ""|mac) ;; *) follows=false ;; esac
        for id in ${themeIds}; do
          for v in v1 v2; do
            src=$sys/$id/$v
            [ -d "$src" ] || continue
            dst=$base/$id/$v
            was=$saved/$id/$v
            mkdir -p "$dst" "$was"
            if [ -z "$(ls -A "$dst")" ] || { $follows && [ -d "$was" ] && diff -rq "$dst" "$was" >/dev/null; }; then
              for f in "$src"/*; do
                [ -f "$f" ] || continue
                put_theme_key "$f" "$dst"
                put_theme_key "$f" "$was"
              done
              rmdir "$dst/.atomicwrite-iliada" "$was/.atomicwrite-iliada" 2>/dev/null || true
            fi
          done
        done
        # Apps built on an older libcosmic (Document Reader) read the theme's
        # version 1, with colours as numbers instead of "#RRGGBBAA". Iliada
        # wrote only version 2, so they saved COSMIC's own theme there and
        # drew in its cyan. Keep version 1 a copy of the person's theme (as
        # Settings does when the style changes).
        for id in com.system76.CosmicTheme.Dark com.system76.CosmicTheme.Light; do
          if [ -d "$base/$id/v2" ]; then
            mkdir -p "$base/$id/v1"
            for f in "$base/$id/v2"/*; do
              if [ -f "$f" ]; then
                gawk '{
                  while (match($0, /"#[0-9A-Fa-f]{6}([0-9A-Fa-f]{2})?"/)) {
                    h = substr($0, RSTART + 2, RLENGTH - 3)
                    a = length(h) == 8 ? strtonum("0x" substr(h, 7, 2)) / 255 : 1
                    c = sprintf("(red: %.7f, green: %.7f, blue: %.7f, alpha: %.7f)", strtonum("0x" substr(h, 1, 2)) / 255, strtonum("0x" substr(h, 3, 2)) / 255, strtonum("0x" substr(h, 5, 2)) / 255, a)
                    $0 = substr($0, 1, RSTART - 1) c substr($0, RSTART + RLENGTH)
                  }
                  print
                }' "$f" > "$base/$id/v1/.$(basename "$f").new"
                mv "$base/$id/v1/.$(basename "$f").new" "$base/$id/v1/$(basename "$f")"
              fi
            done
          fi
        done
        # Dark mode for a new person. Leave a choice they already made.
        mode=$base/com.system76.CosmicTheme.Mode/v1
        sys_mode=$sys/com.system76.CosmicTheme.Mode/v1
        if [ ! -e "$mode/is_dark" ] && [ -f "$sys_mode/is_dark" ]; then
          mkdir -p "$mode"
          cp -L "$sys_mode/is_dark" "$mode"/
          if [ -f "$sys_mode/auto_switch" ] && [ ! -e "$mode/auto_switch" ]; then
            cp -L "$sys_mode/auto_switch" "$mode"/
          fi
          chmod -R u+w "$mode"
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
        comp=$base/com.system76.CosmicComp/v1
        # Someone new starts with the Mac behaviours of the default style:
        # its shortcuts, a green button that opens full screen, trackpad
        # gestures, and workspaces side by side. Someone who only updated
        # keeps their keys. (Also written as Settings' own choices, so its
        # "Also use Mac behaviour" shows them and can turn them off.)
        put_value() {
          mkdir -p "$base/$1/v1/.atomicwrite-iliada"
          printf '%s' "$3" > "$base/$1/v1/.atomicwrite-iliada/$2"
          mv "$base/$1/v1/.atomicwrite-iliada/$2" "$base/$1/v1/$2"
          rmdir "$base/$1/v1/.atomicwrite-iliada"
        }
        if [ "$new_person" = true ] && [ ! -e "$comp/mac_shortcuts" ] && $follows; then
          for key in mac_shortcuts mac_gestures; do
            put_value com.system76.CosmicComp "$key" true
            put_value org.iliada.Style "$key" true
          done
          put_value com.system76.CosmicTk maximize_full_screen true
          put_value org.iliada.Style maximize_full_screen true
          put_value org.iliada.Style mac_behaviour true
          put_value com.system76.CosmicComp workspaces \
            '(workspace_mode:OutputBound,workspace_layout:Horizontal,action_on_typing:None,workspace_wraparound:true)'
        fi
        sys_comp=$sys/com.system76.CosmicComp/v1
        mkdir -p "$comp"
        if [ -d "$sys_comp" ]; then
          for src in "$sys_comp"/*; do
            [ -f "$src" ] || continue
            key=$(basename "$src")
            case "$key" in .*) continue ;; esac
            if [ ! -e "$comp/$key" ]; then
              mkdir -p "$comp/.atomicwrite-iliada"
              cp -L "$src" "$comp/.atomicwrite-iliada/$key"
              mv "$comp/.atomicwrite-iliada/$key" "$comp/$key"
              rmdir "$comp/.atomicwrite-iliada"
            fi
          done
        fi
        if [ ! -e "$comp/mac_shortcuts" ]; then
          mkdir -p "$comp/.atomicwrite-iliada"
          printf false > "$comp/.atomicwrite-iliada/mac_shortcuts"
          mv "$comp/.atomicwrite-iliada/mac_shortcuts" "$comp/mac_shortcuts"
          rmdir "$comp/.atomicwrite-iliada"
        fi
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
      '';
    };
    services.displayManager.cosmic-greeter.enable = true;
    # Its helper reads each person's theme; for someone who never signed in
    # that is the system's defaults (the Iliad theme), which it finds only
    # through XDG_DATA_DIRS (a system service has none).
    systemd.services.cosmic-greeter-daemon.environment.XDG_DATA_DIRS = "/run/current-system/sw/share";
    services.displayManager.autoLogin = lib.mkIf (cfg.autoLoginUser != null) {
      enable = true;
      user = cfg.autoLoginUser;
    };
    hardware.graphics.enable = true;
    # Desktop apps reach portals; the Iliada broker will back these in Phase 2.
    xdg.portal.enable = true;
  };
}
