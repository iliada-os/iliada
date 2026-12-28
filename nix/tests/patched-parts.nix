# Iliada changes parts of COSMIC (nix/modules/desktop.nix). When nixpkgs gives
# a part another name, the change goes to a package nobody uses, and nothing
# says so: "cosmic-applibrary" became "cosmic-app-library", and Applications
# ran without any of Iliada's changes. So each part Iliada changes must be
# the one that is in the system.
{ pkgs, self }:
let
  inherit (pkgs) lib;
  machine = self.nixosConfigurations.dev-vm-ci-x86_64;
  inherit (machine) config;
  changed = lib.unique (lib.filter (lib.hasPrefix "cosmic-")
    (lib.concatMap (overlay: lib.attrNames (overlay machine.pkgs machine.pkgs)) config.nixpkgs.overlays));
  used = map (p: p.outPath) (lib.filter lib.isDerivation
    (config.environment.systemPackages ++ config.systemd.packages ++ config.services.dbus.packages));
  unused = lib.filter (name: !(lib.elem machine.pkgs.${name}.outPath used)) changed;
in
assert lib.assertMsg (lib.length changed > 10) "patched-parts.nix no longer finds the changed parts";
assert lib.assertMsg (unused == [ ])
  "changed in nix/modules/desktop.nix, but not what the system uses (renamed in nixpkgs?): ${toString unused}";
pkgs.runCommand "iliada-patched-parts" { } "touch $out"
