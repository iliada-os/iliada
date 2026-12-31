# Branding: "Iliada" in /etc/os-release, the boot menu and the greeter, and
# its logo, a Greek helmet (περικεφαλαία) with a horsehair crest: the
# `iliada` icon, and the picture `fastfetch` / `neofetch` show.
# The distribution ID stays "nixos" so NixOS tooling keeps working.
{ config, pkgs, ... }:
let
  branding = pkgs.runCommand "iliada-branding" {
    nativeBuildInputs = [ pkgs.librsvg ];
  } ''
    # The named `iliada` icon is the navy tile (greeter, About, launcher).
    # The unpadded mark stays in pixmaps for places that want the helmet alone.
    install -Dm644 ${../branding/iliada-icon.svg} $out/share/icons/hicolor/scalable/apps/iliada.svg
    install -Dm644 ${../branding/iliada.svg} $out/share/pixmaps/iliada.svg
    for sz in 16 24 32 48 64 128 256 512; do
      mkdir -p $out/share/icons/hicolor/''${sz}x''${sz}/apps
      rsvg-convert -w $sz -h $sz ${../branding/iliada-icon.svg} \
        -o $out/share/icons/hicolor/''${sz}x''${sz}/apps/iliada.png
    done
    install -Dm644 ${../branding/logo.txt} $out/share/iliada/logo.txt
    substitute ${../branding/fastfetch.jsonc} $out/share/iliada/fastfetch.jsonc \
      --replace-fail @logo@ $out/share/iliada/logo.txt
  '';
  # The Iliada style's own icons, as an icon theme: bronze and red, after the
  # Greeks. Every other style shows the plain ones. An app of ours without
  # one here would be the only plain icon among them, so the build stops.
  greekIcons = iconTheme "Iliada" "Icons after the Greeks" ../branding/iliada-icons;
  # The plain icons for dark mode: black where the others are white, and
  # deeper colours.
  darkIcons = iconTheme "IliadaDark" "Iliada's icons for dark mode" ../branding/dark-icons;
  # Icons in one colour (Settings, Style, Icons) are made on the computer into
  # the person's own folder, in two themes used in turn
  # (apps/iliada-settings/src/icons.rs). Here is only what they are; an icon
  # they have not is the dark one.
  oneColourIcons = pkgs.runCommand "iliada-icons-one-colour" { } ''
    for name in IliadaOneA IliadaOneB; do
      mkdir -p $out/share/icons/$name
      printf '[Icon Theme]\nName=%s\nComment=Icons in one colour\nHidden=true\nInherits=IliadaDark,Cosmic,Pop,hicolor\nDirectories=scalable/apps\n\n[scalable/apps]\nSize=128\nMinSize=8\nMaxSize=512\nContext=Applications\nType=Scalable\n' $name > $out/share/icons/$name/index.theme
    done
  '';
  iconTheme = name: comment: icons: pkgs.runCommand "iliada-icons-${name}" {
    nativeBuildInputs = [ pkgs.librsvg ];
  } ''
    icons=${icons}
    for plain in ${../branding/cosmic-icons}/*.svg ${../../apps}/*/res/org.iliada.*.svg; do
      name=$(basename "$plain")
      [ -f "$icons/$name" ] || {
        echo "the ${name} icons have no $name" >&2
        exit 1
      }
    done
    theme=$out/share/icons/${name}
    install -Dm644 -t $theme/scalable/apps $icons/*.svg
    ln -s org.iliada.Agora.svg $theme/scalable/apps/org.iliada.Store.svg
    folders=scalable/apps
    for sz in 16 24 32 48 64 128 256 512; do
      folders=$folders,''${sz}x''${sz}/apps
      mkdir -p $theme/''${sz}x''${sz}/apps
      for svg in $theme/scalable/apps/*.svg; do
        rsvg-convert -w $sz -h $sz "$svg" -o "$theme/''${sz}x''${sz}/apps/$(basename "$svg" .svg).png"
      done
    done
    {
      printf '[Icon Theme]\nName=${name}\nComment=%s\nInherits=Cosmic,Pop,hicolor\nDirectories=%s\n' ${pkgs.lib.escapeShellArg comment} $folders
      printf '\n[scalable/apps]\nSize=128\nMinSize=8\nMaxSize=512\nContext=Applications\nType=Scalable\n'
      for sz in 16 24 32 48 64 128 256 512; do
        printf '\n[%s/apps]\nSize=%s\nContext=Applications\nType=Fixed\n' ''${sz}x''${sz} $sz
      done
    } > $theme/index.theme
  '';
  # neofetch is no longer maintained; fastfetch is its successor.
  neofetch = pkgs.writeShellScriptBin "neofetch" ''exec ${pkgs.fastfetch}/bin/fastfetch "$@"'';
in
{
  system.nixos.distroName = "Iliada";
  # What people see (fastfetch, Settings, the report): Iliada's own version.
  # VERSION_ID stays the NixOS release, which NixOS tooling reads.
  system.nixos.extraOSReleaseArgs = {
    LOGO = "iliada";
    VERSION = config.iliada.version;
    PRETTY_NAME = "Iliada ${config.iliada.version}";
    HOME_URL = "https://iliada-os.com";
    BUG_REPORT_URL = "https://github.com/iliada-os/iliada/issues";
  };
  environment.systemPackages = [ branding greekIcons darkIcons oneColourIcons pkgs.fastfetch neofetch ];
  environment.etc."xdg/fastfetch/config.jsonc".source = "${branding}/share/iliada/fastfetch.jsonc";
}
