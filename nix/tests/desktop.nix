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
      };
    };
    # No internet here.
    systemd.services.iliada-store-sync.enable = lib.mkForce false;
    systemd.timers.iliada-store-sync.enable = lib.mkForce false;
    system.stateVersion = "25.11";
  };

  testScript = ''
    import json

    def session(command):
        """Runs `command` as the signed-in person, in their session."""
        env = (
            "XDG_RUNTIME_DIR=/run/user/$(id -u) WAYLAND_DISPLAY=wayland-1 "
            "DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$(id -u)/bus"
        )
        return machine.succeed(f"su - iliada -c {json.dumps(env + ' ' + command)}")

    def running(name):
        return int(machine.succeed(f"pgrep -c -fx '{name}' || true").strip() or 0)

    machine.wait_for_unit("display-manager.service")

    with subtest("the person is signed in and the bar and dock are up"):
        # By its command line: NixOS starts it through a renamed wrapper.
        machine.wait_until_succeeds("pgrep -u iliada -f bin/cosmic-panel", timeout=600)
        machine.wait_until_succeeds("test -S /run/user/1000/wayland-1", timeout=60)
        machine.sleep(20)
        machine.screenshot("desktop")

    with subtest("Iliada's services run in the session"):
        for unit in ["iliada-notifyd", "iliada-searchd", "iliada-phoned", "iliada-control"]:
            machine.wait_until_succeeds(
                f"su - iliada -c 'XDG_RUNTIME_DIR=/run/user/1000 systemctl --user is-active {unit}'", timeout=120
            )
        failed = session("systemctl --user --failed --no-legend --plain | cut -d' ' -f1").split()
        assert not failed, f"failed in the session: {failed}"
        failed = machine.succeed("systemctl --failed --no-legend --plain | cut -d' ' -f1").split()
        assert not failed, f"failed at start-up: {failed}"

    with subtest("the Welcome window opens before setup is finished"):
        machine.wait_until_succeeds("pgrep -u iliada -f 'iliada-setup --first-run'", timeout=120)
        machine.succeed("pkill -u iliada -f 'iliada-setup --first-run'")

    with subtest("Settings opens one window, also when asked twice at once"):
        session("setsid cosmic-settings >/dev/null 2>&1 & sleep 1; setsid cosmic-settings >/dev/null 2>&1 &")
        machine.wait_until_succeeds(
            "su - iliada -c 'DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus "
            "busctl --user status com.system76.CosmicSettings'",
            timeout=120,
        )
        machine.sleep(10)
        assert running("cosmic-settings") == 1, f"{running('cosmic-settings')} Settings windows"
        # Asked again once it is open: still one.
        session("setsid cosmic-settings >/dev/null 2>&1 &")
        machine.sleep(10)
        assert running("cosmic-settings") == 1, f"{running('cosmic-settings')} Settings windows"
        machine.screenshot("settings")
        machine.succeed("pkill -fx cosmic-settings")

    with subtest("the Welcome window stays closed once setup is finished"):
        machine.succeed("su - iliada -c 'mkdir -p ~/.config/iliada && touch ~/.config/iliada/setup-done'")
        session("iliada-setup --first-run")
        assert machine.succeed("pgrep -u iliada -f 'iliada-setup --first-run' || echo none").strip() == "none"
  '';
}
