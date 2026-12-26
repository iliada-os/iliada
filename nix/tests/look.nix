# What a sign-in sets up for a person (nix/modules/look.sh), tried on made-up
# homes: someone new, someone whose first sign-in was cut off, someone with
# choices of their own.
{ pkgs, self }:
let config = self.nixosConfigurations.dev-vm-ci-x86_64.config;
in
pkgs.runCommand "iliada-look-test"
{
  nativeBuildInputs = [ pkgs.diffutils pkgs.gawk ];
  ILIADA_THEME_IDS = config.systemd.user.services.iliada-look.environment.ILIADA_THEME_IDS;
} ''
  bash ${./look-test.sh} ${../modules/look.sh}
  touch $out
''
