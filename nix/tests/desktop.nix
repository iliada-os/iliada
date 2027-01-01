# The desktop: the person is signed in, the bar and dock come up, Iliada's
# own services run in the session, the Welcome window opens until setup is
# finished, and Settings opens one window however often it is asked for.
{ pkgs, self, fixtures }:
{
  name = "iliada-system-desktop";
  # Iliada's modules add their own package changes (COSMIC patches).
  node.pkgsReadOnly = false;

  nodes.machine = { lib, ... }: {
    imports = [ self.nixosModules.default ];
    nixpkgs.hostPlatform = pkgs.stdenv.hostPlatform.system;
    virtualisation = {
      memorySize = 4096;
      cores = 2;
      diskSize = 8192;
      # A screen for the compositor (as in the dev VM): virtio GPU, drawn
      # with Mesa's software renderer.
      qemu.options = [ "-vga none" "-device virtio-vga,xres=1280,yres=800" ];
    };
    users.users.iliada = {
      isNormalUser = true;
      extraGroups = [ "wheel" ];
      initialPassword = "iliada";
    };
    iliada = {
      applications.list = "/var/lib/iliada/apps.toml";
      isolation.defaultTier = "namespace";
      broker.frontend = "deny";
      desktop = {
        enable = true;
        autoLoginUser = "iliada";
        # Compiled without link-time optimisation: hours quicker on CI.
        quickBuild = true;
      };
    };
    # No internet here.
    systemd.services.iliada-store-sync.enable = lib.mkForce false;
    systemd.timers.iliada-store-sync.enable = lib.mkForce false;
    system.stateVersion = "25.11";
  };

  testScript = ''
    import json
    import shlex

    def session(command):
        """Runs `command` (bash) as the signed-in person, in their session.
        Not through their login shell (fish)."""
        env = (
            "HOME=/home/iliada XDG_RUNTIME_DIR=/run/user/1000 WAYLAND_DISPLAY=wayland-1 "
            "DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus"
        )
        return machine.succeed(f"runuser -u iliada -- env {env} bash -c {shlex.quote(command)}")

    # The process list, one command line a line, read from /proc (not
    # pgrep: Iliada's Rust command-line tools take other options).
    # The shell running the check, its parent (`timeout ... bash -c`) and
    # the loop's own subshell, whose command lines hold the pattern too, and
    # the searching grep are left out. Patterns start at the program's name
    # (^) as well.
    EACH = "for p in /proc/[0-9]*; do case \"''${p#/proc/}\" in \"$$\"|\"$PPID\"|\"$BASHPID\") continue;; esac; "
    PROCS = EACH + "tr '\\0' ' ' < $p/cmdline 2>/dev/null; echo; done | grep -v '^grep '"

    def screen(name):
        """What is on the screen now, one byte for red, green and blue each."""
        picture = machine.state_dir / f"{name}.ppm"
        machine.send_monitor_command(f"screendump {picture}")
        return picture.read_bytes()

    def changed(before, after):
        """How much of the screen is different, from 0 to 1."""
        assert len(before) == len(after), "the screen's size changed"
        return sum(a != b for a, b in zip(before[::30], after[::30])) / len(before[::30])

    def running(pattern):
        """How many processes have a command line matching `pattern` (grep -E).

        grep reads to the end: an early exit (-q) breaks the pipe, which
        fails the command.
        """
        return int(machine.succeed(f"{PROCS} | grep -cE '{pattern}' || true").strip() or 0)

    def wait_running(pattern, timeout):
        machine.wait_until_succeeds(f"{PROCS} | grep -E '{pattern}' >/dev/null", timeout=timeout)

    def stop(pattern):
        machine.succeed(
            EACH + "tr '\\0' ' ' < $p/cmdline 2>/dev/null | "
            f"grep -E '{pattern}' >/dev/null && kill -KILL ''${{p#/proc/}}; done; true"
        )

    machine.wait_for_unit("display-manager.service")

    with subtest("the person is signed in and the bar and dock are up"):
        wait_running("^(/[^ ]*/)?cosmic-panel ", 600)
        machine.wait_until_succeeds("test -S /run/user/1000/wayland-1", timeout=60)
        machine.sleep(20)
        machine.screenshot("desktop")

    with subtest("someone new has the Mac behaviours of the default style"):
        for key, value in {
            "com.system76.CosmicComp/v1/mac_shortcuts": "true",
            "com.system76.CosmicComp/v1/mac_gestures": "true",
            "com.system76.CosmicTk/v1/maximize_full_screen": "true",
            "org.iliada.Style/v1/mac_behaviour": "true",
        }.items():
            now = session(f"cat ~/.config/cosmic/{key}").strip()
            assert now == value, f"{key} is {now}"
        now = session("cat ~/.config/cosmic/com.system76.CosmicComp/v1/workspaces")
        assert "workspace_layout:Horizontal" in now, now

    with subtest("Iliada's services run in the session"):
        for unit in ["iliada-notifyd", "iliada-searchd", "iliada-phoned", "iliada-control"]:
            machine.wait_until_succeeds(
                f"runuser -u iliada -- env XDG_RUNTIME_DIR=/run/user/1000 systemctl --user is-active {unit}",
                timeout=120,
            )
        # Started with the desktop, they know its display: clipboard
        # history and open windows need it.
        for unit in ["iliada-searchd", "iliada-phoned", "iliada-control"]:
            pid = session(f"systemctl --user show -p MainPID --value {unit}").strip()
            machine.succeed(f"grep -qz '^WAYLAND_DISPLAY=' /proc/{pid}/environ")
        failed = session("systemctl --user --failed --no-legend --plain | cut -d' ' -f1").split()
        assert not failed, f"failed in the session: {failed}"
        failed = machine.succeed("systemctl --failed --no-legend --plain | cut -d' ' -f1").split()
        assert not failed, f"failed at start-up: {failed}"

    with subtest("the Welcome window opens before setup is finished"):
        wait_running("^(/[^ ]*/)?iliada-setup --first-run", 120)
        stop("^(/[^ ]*/)?iliada-setup --first-run")
        machine.wait_until_succeeds(f"! {PROCS} | grep -E '^(/[^ ]*/)?iliada-setup --first-run'", timeout=30)

    with subtest("Tab does not go to the window's own buttons, where Enter closes it"):
        session("setsid iliada-contacts >/tmp/contacts.log 2>&1 &")
        wait_running("^(/[^ ]*/)?iliada-contacts", 120)
        machine.sleep(10)
        machine.send_key("tab")
        machine.sleep(1)
        machine.send_key("ret")
        machine.sleep(5)
        assert running("^(/[^ ]*/)?iliada-contacts") == 1, "Tab and Enter closed Contacts"
        stop("^(/[^ ]*/)?iliada-contacts")

    with subtest("the sign-in screen does not wait for the rest to start"):
        kind = machine.succeed("systemctl show -P Type greetd.service").strip()
        assert kind == "simple", f"greetd is {kind}: idle waits up to 5 seconds"

    with subtest("printers are in Settings, and the person can change them"):
        machine.succeed("grep -qx NoDisplay=true /run/current-system/sw/share/applications/cups.desktop")
        # CUPS only starts helpers that belong to root. Where the store belongs
        # to the person building (a Nix without its daemon) it would refuse
        # its notifier and try again without end, so it gets root's own copy.
        machine.succeed(
            "bin=$(awk '$1 == \"ServerBin\" { print $2 }' /etc/cups/cups-files.conf) && "
            "dir=$(readlink -f \"$bin/notifier\") && test -d \"$dir\" && "
            "cp -rL \"$dir\" /run/cups-notifier && chown -R root:root /run/cups-notifier && "
            "mount --bind /run/cups-notifier \"$dir\""
        )
        # What the page runs, without a password.
        session("lpadmin -p Test_Printer -D 'Test Printer' -v file:/dev/null -E </dev/null")
        session("lpadmin -d Test_Printer </dev/null")
        session("LC_ALL=C.UTF-8 lpstat -l -p | grep -q 'Description: Test Printer'")
        session("setsid cosmic-settings iliada printers >/tmp/printers.log 2>&1 &")
        wait_running("^(/[^ ]*/)?cosmic-settings iliada printers", 120)
        machine.sleep(10)
        assert running("^(/[^ ]*/)?cosmic-settings iliada printers") == 1, "the Printers page closed"
        stop("^(/[^ ]*/)?cosmic-settings iliada printers")
        session("lpadmin -x Test_Printer </dev/null")

    with subtest("what is typed as Homer opens reaches him"):
        dark = "/home/iliada/.config/cosmic/com.system76.CosmicTheme.Mode/v1/is_dark"
        session("setsid iliada-assistant-app >/tmp/homer.log 2>&1 &")
        wait_running("^(/[^ ]*/)?iliada-assistant-app", 120)
        machine.sleep(10)
        for mode, value in [("light", "false"), ("dark", "true")]:
            machine.send_chars(f"{mode} mode\n")
            machine.wait_until_succeeds(f"grep -qx {value} {dark}", timeout=30)
            machine.sleep(3)
        stop("^(/[^ ]*/)?iliada-assistant-app")

    with subtest("a window has a title before anything is open in it"):
        for app, title in [("cosmic-viewer", "Photos"), ("cosmic-player", "Media Player"), ("cosmic-reader", "Document Reader")]:
            session(f"setsid {app} >/tmp/{app}.log 2>&1 &")
            wait_running(f"^(/[^ ]*/)?{app}", 120)
            machine.wait_until_succeeds(
                "runuser -u iliada -- env XDG_RUNTIME_DIR=/run/user/1000 WAYLAND_DISPLAY=wayland-1 "
                f"DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus iliada see | grep -qF '\"title\": \"{title}\"'",
                timeout=60,
            )
            stop(f"^(/[^ ]*/)?{app}")

    with subtest("everyday files have an app that opens them"):
        kinds = "image/jpeg image/png text/plain application/pdf video/mp4 inode/directory"
        kinds += " x-scheme-handler/mailto x-scheme-handler/http x-scheme-handler/https"
        kinds += " audio/mpeg audio/mp4 audio/flac audio/ogg audio/vnd.wave audio/x-ms-wma"
        # By the names these kinds have now, not the ones the apps tell.
        kinds += " video/matroska video/vnd.avi audio/x-m4b text/markdown text/x-log application/yaml"
        for kind in kinds.split():
            app = session(f"XDG_DATA_DIRS=/run/current-system/sw/share xdg-mime query default {kind}").strip()
            assert app.endswith(".desktop"), f"nothing opens {kind}"

    with subtest("F11 opens full screen and Esc leaves it, in apps with and without Wayland's window state"):
        # Each app's own messages to the desktop tell what it asked for.
        for app in ["cosmic-reader", "cosmic-player", "cosmic-edit"]:
            output = f"/tmp/{app}.log"
            session(f"WAYLAND_DEBUG=1 setsid {app} >{output} 2>&1 &")
            machine.wait_until_succeeds(f"grep -q 'get_toplevel' {output}", timeout=120)
            machine.sleep(10)
            machine.send_key("f11")
            machine.wait_until_succeeds(f"grep -E '[.]set_fullscreen' {output}", timeout=30)
            machine.sleep(3)
            machine.send_key("esc")
            machine.wait_until_succeeds(f"grep -E '[.]unset_fullscreen' {output}", timeout=30)
            stop(f"^(/[^ ]*/)?{app}")

    with subtest("Settings opens one window, also when asked twice at once"):
        session("setsid cosmic-settings >/tmp/settings-1.log 2>&1 & sleep 1; setsid cosmic-settings >/tmp/settings-2.log 2>&1 &")
        try:
            machine.wait_until_succeeds(
                "runuser -u iliada -- env DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus "
                "busctl --user status com.system76.CosmicSettings",
                timeout=120,
            )
        except Exception:
            print(machine.execute("tail -20 /tmp/settings-1.log /tmp/settings-2.log")[1])
            raise
        machine.sleep(10)
        assert running("^(/[^ ]*/)?cosmic-settings $") == 1, f"{running('^(/[^ ]*/)?cosmic-settings $')} Settings"
        # Asked again once it is open: still one.
        session("setsid cosmic-settings >/tmp/settings-3.log 2>&1 &")
        machine.sleep(10)
        assert running("^(/[^ ]*/)?cosmic-settings $") == 1, f"{running('^(/[^ ]*/)?cosmic-settings $')} Settings"
        machine.screenshot("settings")

    with subtest("a Settings that stopped answering and went away leaves one, not one per click"):
        settings = "^(/[^ ]*/)?cosmic-settings $"
        owner = "busctl --user status com.system76.CosmicSettings | sed -n 's/^PID=//p'"
        stuck = session(owner).strip()
        machine.succeed(f"kill -STOP {stuck}")
        session("for i in 1 2 3; do setsid cosmic-settings >/tmp/settings-again-$i.log 2>&1 & done")
        machine.sleep(5)
        assert running(settings) == 4, "the clicks should be waiting for the open Settings"
        machine.succeed(f"kill -KILL {stuck}")
        machine.wait_until_succeeds(f"test $({PROCS} | grep -cE '{settings}') = 1", timeout=120)
        machine.sleep(10)
        assert running(settings) == 1, f"one Settings should be left, not {running(settings)}"
        assert session(owner).strip() != stuck, "the one left should answer"
        stop(settings)

    with subtest("agora opens one window, also when asked three times at once"):
        session("for i in 1 2 3; do setsid iliada-store-gui >/tmp/agora-$i.log 2>&1 & done")
        machine.wait_until_succeeds(
            "runuser -u iliada -- env DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus "
            "busctl --user status org.iliada.Agora",
            timeout=120,
        )
        machine.sleep(10)
        assert running("^(/[^ ]*/)?iliada-store-gui $") == 1, "one agora"
        stop("^(/[^ ]*/)?iliada-store-gui $")

    with subtest("workspaces left one above the other are put side by side for the Mac shortcuts"):
        session(
            "cd ~/.config/cosmic/com.system76.CosmicComp/v1 && printf true > mac_shortcuts && "
            "echo '(workspace_mode:OutputBound,workspace_layout:Vertical,action_on_typing:None,workspace_wraparound:true)' > workspaces && "
            "rm -f ~/.local/state/iliada/look/workspaces-side-by-side"
        )
        session("systemctl --user restart iliada-look")
        now = session("cat ~/.config/cosmic/com.system76.CosmicComp/v1/workspaces")
        assert "workspace_layout:Horizontal" in now and "workspace_wraparound:true" in now, now

    with subtest("the Welcome window stays closed once setup is finished"):
        session("mkdir -p ~/.config/iliada && touch ~/.config/iliada/setup-done")
        session("iliada-setup --first-run")
        left = machine.succeed(f"{PROCS} | grep -E '^(/[^ ]*/)?iliada-setup' || true")
        assert not left.strip(), f"still running: {left}"

    with subtest("the window in front is known, and an app kept out of the clipboard history is"):
        def until(true, timeout):
            for _ in range(timeout):
                if true():
                    return
                machine.sleep(1)
            raise Exception(f"not in {timeout} seconds; now: {see()}")

        def see():
            return json.loads(session("iliada see"))

        def ask_search(request):
            return json.loads(session(f"echo {shlex.quote(json.dumps(request))} | ${pkgs.netcat}/bin/nc -N -U $XDG_RUNTIME_DIR/iliada-searchd.sock"))

        def kept(text):
            return text in json.dumps(ask_search({"op": "clipboard", "query": "", "limit": 20}))

        session("setsid cosmic-edit >/dev/null 2>&1 &")
        front = "com.system76.CosmicEdit"
        until(lambda: see()["in_front"] == front, 120)
        session("echo -n a-plain-copy | wl-copy")
        until(lambda: kept("a-plain-copy"), 30)
        ask_search({"op": "clipboard_exclude", "app": front, "exclude": True})
        session("echo -n a-hidden-copy | wl-copy")
        machine.sleep(3)
        assert not kept("a-hidden-copy"), "a copy from an app that is kept out was kept"
        ask_search({"op": "clipboard_exclude", "app": front, "exclude": False})
        session("iliada do change_window do=minimize app='Text Editor'")
        until(lambda: any(w["app"] == front and w.get("minimized") for w in see()["windows"]), 30)
        stop("^(/[^ ]*/)?cosmic-edit")

    with subtest("dark or light, chosen by Homer, stays when the sun sets"):
        mode = "~/.config/cosmic/com.system76.CosmicTheme.Mode/v1"
        session(f"echo -n true > {mode}/auto_switch")
        session("iliada do set_appearance dark=no")
        assert session(f"cat {mode}/auto_switch {mode}/is_dark") == "falsefalse"

    with subtest("the icons follow dark and light by themselves"):
        icons = lambda: session("cat ~/.config/cosmic/com.system76.CosmicTk/v1/icon_theme")
        until(lambda: icons() == '"Cosmic"', 30)
        session("iliada do set_appearance dark=yes")
        until(lambda: icons() == '"IliadaDark"', 30)
        session("iliada do set_appearance dark=no")
        until(lambda: icons() == '"Cosmic"', 30)

    with subtest("icons in one colour, as chosen, and new ones when it changes"):
        files = lambda: session(f"cat ~/.local/share/icons/{icons().strip(chr(34))}/scalable/apps/com.system76.CosmicFiles.svg")
        session("iliada do settings_change_icons how=orange")
        orange = icons()
        assert orange.startswith('"IliadaOne'), orange
        drawn = files()
        assert "url(#one)" in drawn
        session("iliada do settings_change_icons how=accent")
        until(lambda: icons() != orange and files() != drawn, 30)
        # Open apps remember a picture by its file: orange is where it was.
        session("iliada do settings_change_icons how=green")
        session("iliada do settings_change_icons how=orange")
        assert (icons(), files()) == (orange, drawn)
        session("iliada do settings_change_icons how=accent")
        # Apps find a theme only if it was there when they started.
        made = session("cd ~/.local/share/icons; ls -d IliadaOne*").split()
        known = session("cd /run/current-system/sw/share/icons; ls -d IliadaOne*").split()
        assert made == known and len(made) == 16, made
        # The accent colour changes, and they follow.
        was = icons()
        session("iliada do settings_set_accent_colour colour=pink")
        until(lambda: icons() != was, 30)
        session("iliada do settings_app_icon_colours how=keep app=Files")
        until(lambda: "url(#one)" not in files(), 30)
        session("iliada do settings_app_icon_colours how=change app=Files")
        session("iliada do settings_set_accent_colour colour=default")
        session("iliada do settings_change_icons how=colour")
        until(lambda: icons() == '"Cosmic"', 30)

    with subtest("chosen twice at once in Applications, an app opens once"):
        terminals = lambda: [w for w in see()["windows"] if w["app"] == "com.system76.CosmicTerm"]
        assert not terminals(), see()
        session("setsid cosmic-app-library >/dev/null 2>&1 &")
        machine.sleep(5)
        machine.send_chars("terminal")
        machine.sleep(3)
        machine.send_chars("\n\n")
        until(terminals, 60)
        machine.sleep(8)
        assert len(terminals()) == 1, see()
        stop("^(/[^ ]*/)?cosmic-term")
        until(lambda: not terminals(), 30)

    with subtest("no app crashes as it closes"):
        # It happened now and then, so more than once each.
        for app in ["cosmic-settings displays", "iliada-store-gui", "cosmic-player"] * 3:
            name = app.split()[0]
            output = "/tmp/closing.log"
            session(f"rm -f {output}; WAYLAND_DEBUG=1 setsid {app} >{output} 2>&1 &")
            machine.wait_until_succeeds(f"grep -q 'get_toplevel' {output}", timeout=120)
            machine.sleep(6)
            machine.send_key("meta_l-q")
            machine.wait_until_fails(f"{PROCS} | grep -E '^(/[^ ]*/)?{name}'", timeout=30)
        crashed = machine.succeed("journalctl -b --no-pager -o cat -t systemd-coredump | grep -E 'cosmic-(setting|player)|iliada-store' || true")
        assert not crashed.strip(), crashed

    with subtest("Workspaces opened and closed quickly stays, and so does the desktop"):
        restarts = "journalctl -b --no-pager -o cat | grep -cE 'restarting process cosmic-(workspaces|comp) ' || true"
        workspaces = "busctl --user call com.system76.CosmicWorkspaces /com/system76/CosmicWorkspaces com.system76.CosmicWorkspaces"
        before = machine.succeed(restarts)
        session(f"for i in $(seq 30); do {workspaces} Show; sleep 0.5; {workspaces} Hide; sleep 0.2; done")
        machine.sleep(3)
        assert machine.succeed(restarts) == before, "Workspaces or the desktop started again"
        # With the last window closed, the connection for the clipboard went too,
        # while it was in use: memory was damaged, and a crash came later.
        threads = session("cat /proc/$(busctl --user status com.system76.CosmicWorkspaces | grep ^PID= | cut -d= -f2)/task/*/comm")
        assert "smithay-clip" in threads, f"the clipboard's connection ended with the window: {threads}"

    # On a busy computer closing and opening again overlap: it stayed on the
    # screen, empty, over every window, and no key or click closed it.
    with subtest("Workspaces closes, also when the computer is busy"):
        machine.send_key("esc")
        machine.sleep(2)
        quick = workspaces.replace("busctl", "busctl --expect-reply=no")
        before = screen("before")
        session(f"{workspaces} Show; sleep 3")
        assert changed(before, screen("open")) > 0.05, "Workspaces did not open"
        session(
            "pid=$(busctl --user status com.system76.CosmicWorkspaces | grep ^PID= | cut -d= -f2); "
            f"{workspaces} Show; sleep 2; for round in 1 2 3; do kill -STOP $pid; "
            f"for i in 1 2 3; do {quick} Hide; {quick} Show; done; kill -CONT $pid; sleep 2; done; "
            f"{workspaces} Hide; sleep 3"
        )
        left = changed(before, screen("closed"))
        assert left < 0.03, f"{left:.0%} of the screen is not as it was before"
        # Told to close before it was there, it came and stayed.
        for round in range(3):
            session(
                "pid=$(busctl --user status com.system76.CosmicWorkspaces | grep ^PID= | cut -d= -f2); "
                f"kill -STOP $pid; for i in 1 2 3; do {quick} Show; {quick} Hide; done; kill -CONT $pid; sleep 4"
            )
            left = changed(before, screen("closed-early"))
            assert left < 0.03, f"round {round}: {left:.0%} of the screen is not as it was before"

    # Every program with this toolkit has the patch: without it, one fills the
    # log by itself when the desktop is gone.
    with subtest("No program was left out of the patch for a quiet end"):
        unpatched = machine.succeed(
            "for f in /run/current-system/sw/bin/* /run/current-system/sw/libexec/* /proc/[0-9]*/exe; do "
            "r=$(readlink -f $f) || continue; echo $r; echo ''${r%/*}/.''${r##*/}-wrapped; done | sort -u"
            " | while read -r f; do [ -f \"$f\" ] && echo \"$f\"; done"
            " | xargs grep -lF 'SCTK dispatch error: ' || true"
        )
        assert not unpatched.strip(), unpatched

    # Before 0.3.16 this library read an object that another thread had just
    # closed: Workspaces crashed now and then. The desktop itself only uses
    # that part when it runs in a window, which it never does here.
    with subtest("No program has the Wayland library that crashes now and then"):
        old = machine.succeed(
            "for f in /run/current-system/sw/bin/* /run/current-system/sw/libexec/* /proc/[0-9]*/exe; do "
            "r=$(readlink -f $f) || continue; echo $r; echo ''${r%/*}/.''${r##*/}-wrapped; done | sort -u"
            " | while read -r f; do [ -f \"$f\" ] && echo \"$f\"; done"
            " | xargs grep -lF '[wayland-backend-sys] libwayland reported an allocation failure'"
            " | grep -v '/[.]\\?cosmic-comp' | xargs -r grep -LF 'NULL user data on object' || true"
        )
        assert not old.strip(), old

    # Last: every open window goes with it.
    with subtest("Search finds windows again after the desktop restarted"):
        follows = (
            "journalctl -b --no-pager _SYSTEMD_USER_UNIT=iliada-searchd.service"
            " | grep -c 'following open windows'"
        )
        before = int(machine.succeed(f"{follows} || true").strip() or 0)
        assert before >= 1, "Search was not following the open windows"
        stop("^(/[^ ]*/)?cosmic-comp")
        machine.wait_until_succeeds(f"test $({follows}) -gt {before}", timeout=120)
        # Every app wrote to the log without a pause until it had ended.
        flood = int(machine.succeed("journalctl -b --no-pager -o cat | grep -cE 'flush the wayland display|SCTK dispatch error' || true"))
        assert flood < 2000, f"{flood} lines in the log about the desktop being gone"
  '';
}
