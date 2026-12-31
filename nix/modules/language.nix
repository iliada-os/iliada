# Languages: Iliada comes in English and Greek (Ελληνικά).
#
# Which one a computer uses is `[language] locale` in settings.toml (changed
# in Settings → Time & Language → Language, or with `iliada language el`);
# settings.nix makes it the system locale. Iliada's own apps and COSMIC's
# follow it after the next login.
{ config, lib, pkgs, ... }:
let
  # A Greek computer types Greek and English; an English one, as a Mac set
  # up in English, only English (Greek can be added in Settings → Keyboard).
  greek = lib.hasPrefix "el" config.i18n.defaultLocale;

  # "GR" of el_GR.UTF-8, and whether people there write AM and PM: the rule of
  # crates/iliada-types/src/hours.rs, from the same list.
  place = builtins.match "[a-z]+_([A-Z]+).*" config.i18n.defaultLocale;
  twelveHour = place != null && lib.elem (lib.head place)
    (lib.splitString " " (lib.trim (builtins.readFile ../../crates/iliada-types/src/twelve-hour.txt)));
in
{
  # Both languages are built in, so switching downloads nothing.
  i18n.extraLocales = [ "en_US.UTF-8/UTF-8" "el_GR.UTF-8/UTF-8" ];

  # Greek letters, polytonic ones too (Homer's "Μῆνιν ἄειδε, θεά"): Noto
  # Sans and Open Sans (COSMIC's interface font) both cover Greek Extended.
  fonts.packages = [ pkgs.noto-fonts pkgs.open-sans ];

  # Keyboard layouts: English (US), and Greek on a Greek computer;
  # Super+Space switches between them (COSMIC's shortcut). A system
  # default: a person's own choice in Settings → Keyboard replaces it.
  environment.systemPackages = [
    (lib.hiPrio (pkgs.runCommand "iliada-keyboard-defaults" { } ''
      d=$out/share/cosmic/com.system76.CosmicComp/v1
      mkdir -p $d
      cat > $d/xkb_config <<'RON'
      (
          rules: "",
          model: "",
          layout: "${if greek then "us,gr" else "us"}",
          variant: "${if greek then "," else ""}",
          options: None,
          repeat_delay: 600,
          repeat_rate: 25,
      )
      RON
    ''))
    # The clock, until someone chooses. Without it the lock screen always said
    # AM and PM, and Settings, when first opened, wrote a rule of its own: a
    # Greek clock went from 13:37 to 1:37 μ.μ. by itself.
    (pkgs.runCommand "iliada-clock-defaults" { } ''
      d=$out/share/cosmic/com.system76.CosmicAppletTime/v1
      mkdir -p $d
      echo -n ${lib.boolToString (!twelveHour)} > $d/military_time
    '')
  ];
}
