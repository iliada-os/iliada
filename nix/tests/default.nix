# Whole-system tests: Iliada boots in a virtual machine and a script uses it
# the way a person would. `nix build .#checks.x86_64-linux.system-core`
# (or system-desktop, system-update) runs one; CI runs them (.github/workflows/system.yml).
{ pkgs, self }:
let
  fixtures = import ./fixtures.nix { inherit pkgs; };
  test = file: pkgs.testers.runNixOSTest (import file { inherit pkgs self fixtures; });
  updateFrom = import ./update.nix { inherit pkgs self; };
in
{
  system-core = test ./core.nix;
  system-desktop = test ./desktop.nix;
  # Every release in releases.nix updates to this code.
  system-update = pkgs.linkFarm "iliada-system-update" ([
    { name = "one-off-jobs"; path = import ./one-off-jobs.nix { inherit pkgs self; }; }
    { name = "look"; path = import ./look.nix { inherit pkgs self; }; }
    { name = "clock"; path = import ./clock.nix { inherit pkgs self; }; }
    { name = "patched-parts"; path = import ./patched-parts.nix { inherit pkgs self; }; }
  ] ++ map (r: { name = "from-${r.version}"; path = updateFrom r; }) (import ./releases.nix));
}
# One at a time, to try by hand: system-update-from-0_2_18, one-off-jobs, look,
# patched-parts, clock.
// { one-off-jobs = import ./one-off-jobs.nix { inherit pkgs self; }; look = import ./look.nix { inherit pkgs self; }; }
// { patched-parts = import ./patched-parts.nix { inherit pkgs self; }; clock = import ./clock.nix { inherit pkgs self; }; }
// pkgs.lib.listToAttrs (map
  (r: pkgs.lib.nameValuePair "system-update-from-${builtins.replaceStrings [ "." ] [ "_" ] r.version}" (updateFrom r))
  (import ./releases.nix))
