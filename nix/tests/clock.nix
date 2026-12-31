# The clock before anyone chose: 24 hours in Greek, AM and PM in US English.
# The top bar, the lock screen and Settings read it from the system's defaults;
# without one, opening Settings changed a Greek clock to "1:37 μ.μ.".
{ pkgs, self }:
let
  inherit (pkgs) lib;
  defaults = locale:
    let
      machine = self.nixosConfigurations.dev-vm-ci-x86_64.extendModules {
        modules = [{ i18n.defaultLocale = lib.mkOverride 10 locale; }];
      };
    in
    lib.findFirst (p: (p.name or "") == "iliada-clock-defaults")
      (throw "the system has no default for the clock")
      machine.config.environment.systemPackages;
  file = "share/cosmic/com.system76.CosmicAppletTime/v1/military_time";
in
pkgs.runCommand "iliada-clock-test" { } ''
  [ "$(cat ${defaults "el_GR.UTF-8"}/${file})" = true ]
  [ "$(cat ${defaults "en_GB.UTF-8"}/${file})" = true ]
  [ "$(cat ${defaults "en_US.UTF-8"}/${file})" = false ]
  touch $out
''
