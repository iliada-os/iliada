# A computer on an older release updates to this code while the "update is
# available" notice is on the screen and nobody answers it: the update ends,
# nothing has failed, the new version runs and the person's files are kept.
# (Up to 0.2.18, a notice left from an earlier version was started again
# for the new one, and the update waited for its answer for ever.)
{ pkgs, self }:
release:
let
  inherit (pkgs) lib;
  old = builtins.getFlake
    "github:iliada-os/iliada/${release.rev}?narHash=${lib.escapeURL release.narHash}";

  machine = flake: extra: { lib, ... }: {
    imports = [ flake.nixosModules.default extra ];
    nixpkgs.hostPlatform = pkgs.stdenv.hostPlatform.system;
    virtualisation = {
      memorySize = 3072;
      cores = 2;
      diskSize = 8192;
    };
    users.users.iliada = {
      isNormalUser = true;
      uid = 1000;
      extraGroups = [ "wheel" ];
      initialPassword = "iliada";
    };
    # A person signed in, so the update has their services to renew.
    services.getty.autologinUser = "iliada";
    iliada = {
      applications.list = "/var/lib/iliada/apps.toml";
      isolation.defaultTier = "namespace";
      broker.frontend = "deny";
      system.updateUrl = "http://127.0.0.1:8099/release.json";
    };
    # Test machines leave this out: it is what an update runs.
    system.switch.enable = true;
    # No internet here.
    systemd.services.iliada-store-sync.enable = lib.mkForce false;
    systemd.timers.iliada-store-sync.enable = lib.mkForce false;
    system.stateVersion = "25.11";
  };

  tools = self.packages.${pkgs.stdenv.hostPlatform.system}.iliada-tools;

  # The same machine with this code: what the update installs.
  new = (pkgs.testers.runNixOSTest {
    name = "iliada-update-target";
    node.pkgsReadOnly = false;
    nodes.machine = machine self {
      # A release always has new programs, so every service that uses them
      # changes. Same programs, new path: true here even when this code's
      # programs are the old release's.
      iliada.package = pkgs.runCommand "iliada-tools-next" { inherit (tools) meta; } ''
        cp -r ${tools} $out
      '';
    };
    testScript = "";
  }).nodes.machine.system.build.toplevel;

  # A real signed manifest (0.2.18's). The old machine says it is 0.0.1, so
  # it is always offered an update, whichever release it is.
  manifest = pkgs.linkFarm "iliada-manifest" [
    { name = "release.json"; path = ./release-manifest/release.json; }
    { name = "release.json.sig"; path = ./release-manifest/release.json.sig; }
  ];

  # A notification service that shows a notice and never gets an answer.
  python = pkgs.python3.withPackages (p: [ p.dbus-next ]);
  notifications = pkgs.writeText "notifications.py" ''
    import asyncio
    from dbus_next.aio import MessageBus
    from dbus_next.service import ServiceInterface, method, signal

    class Notifications(ServiceInterface):
        def __init__(self):
            super().__init__("org.freedesktop.Notifications")

        @method()
        def Notify(self, app: "s", replaces: "u", icon: "s", summary: "s", body: "s",
                   actions: "as", hints: "a{sv}", timeout: "i") -> "u":
            with open("/tmp/notices", "a") as f:
                f.write(summary + "\n")
            return 1

        @method()
        def CloseNotification(self, id: "u"):
            pass

        @method()
        def GetCapabilities(self) -> "as":
            return ["actions", "body"]

        @method()
        def GetServerInformation(self) -> "ssss":
            return ["test", "iliada", "1", "1.2"]

        @signal()
        def ActionInvoked(self) -> "us":
            return [0, ""]

        @signal()
        def NotificationClosed(self) -> "uu":
            return [0, 0]

    async def main():
        bus = await MessageBus().connect()
        bus.export("/org/freedesktop/Notifications", Notifications())
        await bus.request_name("org.freedesktop.Notifications")
        await bus.wait_for_disconnect()

    asyncio.run(main())
  '';
in
old.inputs.nixpkgs.legacyPackages.${pkgs.stdenv.hostPlatform.system}.testers.runNixOSTest {
  name = "iliada-update-from-${release.version}";
  node.pkgsReadOnly = false;

  nodes.machine = machine old ({ lib, ... }: {
    systemd.services.iliada-system.environment.ILIADA_VERSION = lib.mkForce "0.0.1";
    virtualisation.additionalPaths = [ new python notifications manifest ];
  });

  testScript = ''
    import shlex

    def person(command):
        """Runs `command` as the signed-in person, in their session."""
        env = "XDG_RUNTIME_DIR=/run/user/1000 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus HOME=/home/iliada"
        return f"runuser -u iliada -- env {env} bash -c {shlex.quote(command)}"

    machine.wait_for_unit("multi-user.target")
    machine.wait_for_unit("iliada-system.service")
    machine.wait_until_succeeds("test -S /run/user/1000/bus", timeout=60)

    with subtest("the notice is on the screen and nobody answers"):
        machine.succeed(person("echo mine > ~/letter.txt"))
        machine.succeed("systemd-run --unit=manifest ${python}/bin/python3 -m http.server 8099 --bind 127.0.0.1 --directory ${manifest}")
        machine.succeed(person("systemd-run --user --unit=notifications ${python}/bin/python3 ${notifications}"))
        machine.wait_until_succeeds("curl -sf http://127.0.0.1:8099/release.json", timeout=30)
        # Finds the update; there is no internet to download it from.
        machine.execute("timeout 60 iliada system update")
        machine.succeed(person("systemctl --user --no-block start iliada-update-notice.service"))
        machine.wait_until_succeeds("grep 'is available' /tmp/notices", timeout=60)
        state = machine.succeed(person("systemctl --user show -P ActiveState iliada-update-notice.service")).strip()
        assert state in ("active", "activating"), state

        # The notice is for an earlier version than the one now offered (a
        # release came out while it was on the screen). A notice is shown
        # once per version, so started again it would show a new one and wait.
        seen = "/home/iliada/.local/state/iliada/update-notice"
        machine.succeed(f"test -s {seen} && echo 0.0.2 > {seen}")

    # Up to 0.2.22 a signal at the wrong moment of the start killed Avahi. It
    # left its pid file, could not start again, and the update "failed".
    if machine.execute("systemctl cat avahi-daemon.service")[0] == 0:
        with subtest("network discovery was killed and left its pid file"):
            machine.succeed("systemctl stop avahi-daemon.socket avahi-daemon.service")
            machine.succeed("install -d -o avahi -g avahi /run/avahi-daemon")
            machine.succeed("echo 999999 > /run/avahi-daemon/pid && chown avahi:avahi /run/avahi-daemon/pid")

    with subtest("the update ends"):
        # As nixos-rebuild runs it. 124: still not done after five minutes.
        code, _ = machine.execute(
            "systemd-run --wait --collect --service-type=exec --unit=switch -E NIXOS_NO_CHECK=1 "
            "-p RuntimeMaxSec=300 ${new}/bin/switch-to-configuration test",
            timeout=360,
        )
        print(machine.execute("journalctl -u switch --no-pager -o cat")[1])
        assert code == 0, f"the update did not end well: {code}"

    with subtest("the new version runs"):
        assert machine.succeed("readlink -f /run/current-system").strip() == "${new}"
        machine.succeed("systemctl restart iliada-system.service")
        for unit in ["iliada-system", "iliada-broker", "iliada-appd"]:
            machine.wait_for_unit(f"{unit}.service")
        version = "${lib.fileContents ../../VERSION}"
        machine.wait_until_succeeds(f"iliada system status | grep -F 'Iliada {version} '", timeout=30)

    with subtest("nothing failed, and the person's file is there"):
        failed = machine.succeed("systemctl --failed --no-legend --plain | cut -d' ' -f1").split()
        failed += machine.succeed(person("systemctl --user --failed --no-legend --plain | cut -d' ' -f1")).split()
        assert not failed, f"failed after the update: {failed}"
        assert machine.succeed("cat /home/iliada/letter.txt").strip() == "mine"

    with subtest("network discovery runs, and new name servers do not signal it"):
        machine.wait_for_unit("avahi-daemon.service")
        # A stand-in that dies of the signal, as Avahi does while it starts.
        machine.succeed("systemd-run --unit=stand-in sleep infinity")
        machine.succeed("cp /run/avahi-daemon/pid /tmp/avahi-pid")
        machine.succeed("systemctl show -P MainPID stand-in > /run/avahi-daemon/pid")
        machine.succeed("resolvconf -u")
        machine.succeed("cat /tmp/avahi-pid > /run/avahi-daemon/pid")
        machine.succeed("systemctl is-active stand-in avahi-daemon")

    with subtest("the notice was shown once, not again by the update"):
        notices = machine.succeed("cat /tmp/notices").splitlines()
        assert len(notices) == 1, notices
  '';
}
