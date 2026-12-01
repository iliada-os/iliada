# The system without the desktop: it starts cleanly, installs an app from
# the app list and runs it in its sandbox, tries a failed install again, and
# lets people added later install and run apps too.
{ pkgs, self, fixtures }:
{
  name = "iliada-system-core";
  # Iliada's modules add their own package changes (COSMIC patches).
  node.pkgsReadOnly = false;

  nodes.machine = { lib, ... }: {
    imports = [ self.nixosModules.default ];
    nixpkgs.hostPlatform = pkgs.stdenv.hostPlatform.system;
    virtualisation = {
      memorySize = 3072;
      cores = 2;
      diskSize = 8192;
    };
    users.users.iliada = {
      isNormalUser = true;
      extraGroups = [ "wheel" ];
      initialPassword = "iliada";
    };
    iliada = {
      applications = {
        list = "/var/lib/iliada/apps.toml";
        ingest.enable = true;
      };
      isolation.defaultTier = "namespace";
      broker.frontend = "deny";
    };
    # No internet here: nothing to fetch Debian's or agora's lists from.
    systemd.services.iliada-store-sync.enable = lib.mkForce false;
    systemd.timers.iliada-store-sync.enable = lib.mkForce false;
    environment.etc."iliada-test/hello.deb".source = fixtures.helloDeb;
    system.stateVersion = "25.11";
  };

  testScript = ''
    import json

    def status(key):
        out = machine.succeed("cat /var/cache/iliada-ingest/status.json 2>/dev/null || echo '{}'")
        return json.loads(out).get(key, {}).get("state")

    def add_to_list(entry):
        machine.succeed(f"printf '\\n[[watch]]\\n{entry}\\n' >> /var/lib/iliada/apps.toml")

    def as_user(user, command):
        return machine.succeed(f"su - {user} -c {json.dumps(command)}")

    machine.wait_for_unit("multi-user.target")

    with subtest("nothing failed at start-up"):
        for unit in ["iliada-system", "iliada-ingest", "iliada-broker", "iliada-appd"]:
            machine.wait_for_unit(f"{unit}.service")
        failed = machine.succeed("systemctl --failed --no-legend --plain | cut -d' ' -f1").split()
        assert not failed, f"failed at start-up: {failed}"

    with subtest("everyone who can log in may run and install apps"):
        groups = machine.succeed("id -nG iliada").split()
        for g in ["iliada-apps", "iliada-sandbox"]:
            assert g in groups, (g, groups)

    with subtest("an app on the app list is installed"):
        add_to_list('url = "file:///etc/iliada-test/hello.deb"')
        machine.wait_until_succeeds("ls -d /Applications/Hello.app", timeout=180)
        machine.wait_until_succeeds(
            "grep -l 'X-Iliada-Bundle=/Applications/Hello.app' /var/lib/iliada-desktop/applications/*.desktop",
            timeout=60,
        )
        assert status("file:///etc/iliada-test/hello.deb") == "installed"

    with subtest("the app runs in its sandbox"):
        out = as_user("iliada", "iliada-run /Applications/Hello.app")
        assert "Hello, world!" in out, out

    with subtest("a failed install is tried again"):
        later = "file:///var/lib/iliada-test/later.deb"
        add_to_list(f'url = "{later}"')
        machine.wait_until_succeeds(f"grep -q '{later}' /var/cache/iliada-ingest/status.json", timeout=60)
        assert status(later) == "failed", status(later)
        # The file arrives (the internet came up): no one asks again.
        machine.succeed("install -D -m 644 /etc/iliada-test/hello.deb /var/lib/iliada-test/later.deb")
        machine.wait_until_succeeds(
            f"jq -e '.[\"{later}\"].state == \"installed\"' /var/cache/iliada-ingest/status.json", timeout=150
        )

    with subtest("a person added later (Settings, Users) may run apps"):
        machine.succeed("useradd -m -s /run/current-system/sw/bin/bash newperson")
        machine.wait_until_succeeds("id -nG newperson | grep -qw iliada-sandbox", timeout=30)
        out = as_user("newperson", "iliada-run /Applications/Hello.app")
        assert "Hello, world!" in out, out
  '';
}
