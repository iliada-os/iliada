# Everyone who can log in may run and install apps, however they were added.
#
# The person who installed Iliada is declared in configuration.nix with
# Iliada's groups. People added later in Settings, Users, are created by
# accounts-daemon, which knows nothing of those groups (and making someone
# an administrator there sets their groups afresh). Without them, apps from
# agora fail with "Permission denied" (/Applications belongs to
# iliada-apps), and apps, Homer's Chrome among them, cannot reach their
# sandbox (iliada-sandbox, kvm).
#
# So a small service adds every person (uid 1000 to 29999 with a login
# shell) to those groups: at boot, and whenever /etc/passwd or /etc/group
# changes. NixOS keeps members added this way across updates
# (users.mutableUsers). A group takes effect at the person's next login;
# a new account gets it before its first.
{ config, lib, pkgs, ... }:
let
  groups = [
    "iliada-apps"
    "iliada-sandbox"
    "kvm"
  ]
  ++ lib.optional config.networking.networkmanager.enable "networkmanager";

  addPeople = pkgs.writeShellScript "iliada-people" ''
    set -u
    while IFS=: read -r name _ uid _ _ _ shell; do
      case "$uid" in "" | *[!0-9]*) continue ;; esac
      [ "$uid" -ge 1000 ] && [ "$uid" -lt 30000 ] || continue
      case "$shell" in "" | */nologin | */false) continue ;; esac
      for group in ${lib.escapeShellArgs groups}; do
        line=$(${pkgs.gnugrep}/bin/grep -m1 "^$group:" /etc/group) || continue
        case ",''${line##*:}," in *",$name,"*) continue ;; esac
        if ${pkgs.shadow}/bin/usermod -a -G "$group" "$name"; then
          echo "$name may now use apps ($group)"
        fi
      done
    done < /etc/passwd
  '';
in
{
  config = lib.mkIf config.users.mutableUsers {
    systemd.services.iliada-people = {
      description = "Let everyone who can log in run and install apps";
      wantedBy = [ "multi-user.target" ];
      before = [ "display-manager.service" ];
      serviceConfig = {
        Type = "oneshot";
        # An update waits for it: never for ever.
        TimeoutStartSec = "2min";
        ExecStart = addPeople;
      };
    };
    # usermod rewrites /etc/group, which starts the service once more; that
    # run finds nothing to do.
    systemd.paths.iliada-people = {
      wantedBy = [ "multi-user.target" ];
      pathConfig.PathChanged = [
        "/etc/passwd"
        "/etc/group"
      ];
    };
  };
}
