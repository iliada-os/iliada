# Things the tests install. The test machines have no internet, so apps
# come from files: a tiny Debian package with a desktop entry and an icon,
# like an app from Debian, made from a static program (no libraries for the
# installer to look up in Debian's index).
{ pkgs }:
{
  helloDeb = pkgs.runCommand "iliada-hello.deb" { nativeBuildInputs = [ pkgs.dpkg ]; } ''
    root=$PWD/pkg
    mkdir -p $root/DEBIAN $root/usr/bin $root/usr/share/applications $root/usr/share/icons/hicolor/scalable/apps
    cp ${pkgs.pkgsStatic.hello}/bin/hello $root/usr/bin/iliada-hello
    chmod 755 $root/usr/bin/iliada-hello
    cat > $root/DEBIAN/control <<CONTROL
    Package: iliada-hello
    Version: 1.0
    Architecture: amd64
    Maintainer: Iliada <tests@iliada-os.invalid>
    Description: Says hello (Iliada's test app)
    CONTROL
    sed -i 's/^ *//' $root/DEBIAN/control
    cat > $root/usr/share/applications/iliada-hello.desktop <<DESKTOP
    [Desktop Entry]
    Type=Application
    Name=Hello
    Exec=iliada-hello
    Icon=iliada-hello
    Categories=Utility;
    DESKTOP
    sed -i 's/^ *//' $root/usr/share/applications/iliada-hello.desktop
    cat > $root/usr/share/icons/hicolor/scalable/apps/iliada-hello.svg <<'SVG'
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><circle cx="32" cy="32" r="30" fill="#b08d57"/></svg>
    SVG
    dpkg-deb --root-owner-group --build $root $out
  '';
}
