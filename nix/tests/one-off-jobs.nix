# An update restarts the jobs whose definition changed and waits until each
# one has started. A one-off job (Type=oneshot) only counts as started when
# it is done, and has no time limit of its own: one that waits for a person
# or a slow download holds the update for as long. So each of Iliada's must
# either be left alone by updates (restartIfChanged = false) or have a time
# limit (TimeoutStartSec).
{ pkgs, self }:
let
  inherit (pkgs) lib;
  systems = {
    desktop = self.nixosConfigurations.dev-vm-ci-x86_64.config;
    installer = self.nixosConfigurations.installer-x86_64.config;
  };
  limited = s:
    let t = s.serviceConfig.TimeoutStartSec or null;
    in t != null && !(lib.elem (toString t) [ "0" "infinity" ]);
  bad = scope: services: lib.concatLists (lib.mapAttrsToList
    (name: s: lib.optional
      (lib.hasPrefix "iliada-" name && s.enable && (s.serviceConfig.Type or "") == "oneshot"
        && s.restartIfChanged && !limited s)
      "${scope}: ${name}")
    services);
  found = lib.concatLists (lib.mapAttrsToList
    (n: c: bad "${n}, system" c.systemd.services ++ bad "${n}, session" c.systemd.user.services)
    systems);
in
pkgs.runCommand "iliada-one-off-jobs" { inherit found; } ''
  if [ -n "$found" ]; then
    echo "These one-off jobs can hold an update for ever (see nix/tests/one-off-jobs.nix):"
    printf '%s\n' "$found"
    exit 1
  fi
  touch $out
''
