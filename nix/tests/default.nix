# Whole-system tests: Iliada boots in a virtual machine and a script uses it
# the way a person would. `nix build .#checks.x86_64-linux.system-core`
# (or system-desktop) runs one; CI runs them (.github/workflows/system.yml).
{ pkgs, self }:
let
  fixtures = import ./fixtures.nix { inherit pkgs; };
  test = file: pkgs.testers.runNixOSTest (import file { inherit pkgs self fixtures; });
in
{
  system-core = test ./core.nix;
  system-desktop = test ./desktop.nix;
}
