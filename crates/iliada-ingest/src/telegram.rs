//! Telegram's own download: not a package but an archive with one program in
//! it. What a package would say besides (its name, its launcher, its icon) is
//! written here.

use anyhow::{Context, Result};

use crate::control::Control;
use crate::deb::{DebArchive, decompress_xz};

const LAUNCHER: &str = "[Desktop Entry]
Type=Application
Name=Telegram
Comment=Chat with your friends and groups
Exec=/opt/telegram/Telegram -- %U
Icon=telegram
StartupWMClass=TelegramDesktop
Categories=Network;InstantMessaging;
MimeType=x-scheme-handler/tg;x-scheme-handler/tonsite;
";
const ICON: &[u8] = include_bytes!("../assets/telegram.png");
/// What it loads while it runs, as far as it is there.
const DEPENDS: &str = "zlib1g, libgtk-3-0t64, libasound2t64, libpulse0, libwayland-client0, libwayland-cursor0, libwayland-egl1, \
    libva2, libva-drm2, libva-x11-2, libx11-xcb1, libxcb-keysyms1, libxcb-record0";
const BLOCK: usize = 512;

/// The version in the name of Telegram's archive, and nothing for other files:
/// `td-setup-linux-x64-7.6.0.tar.xz`, or `tsetup.5.9.0.tar.xz` as it was.
pub fn version(file: &str) -> Option<&str> {
    let name = file.strip_suffix(".tar.xz")?;
    let version = name.strip_prefix("tsetup.").or_else(|| name.strip_prefix("td-setup-linux-x64-"))?;
    version.starts_with(|c: char| c.is_ascii_digit()).then_some(version)
}

/// The archive as if it were a package.
pub fn open(bytes: &[u8], version: &str, limit: u64) -> Result<DebArchive> {
    let mut data = decompress_xz(bytes, limit)?;
    let (at, size) = {
        let mut tar = tar::Archive::new(data.as_slice());
        let mut found = None;
        for entry in tar.entries()? {
            let entry = entry?;
            if entry.path()?.as_os_str() == "Telegram/Telegram" {
                found = Some((usize::try_from(entry.raw_file_position())?, usize::try_from(entry.size())?));
                break;
            }
        }
        found.context("Telegram's archive has no Telegram/Telegram")?
    };
    // The program is big: its part of the archive stays where it is, under a
    // new name, and the rest (Telegram's own updater) is cut away.
    data.truncate(at + size.next_multiple_of(BLOCK));
    data.drain(..at - BLOCK);
    data[..BLOCK].copy_from_slice(header("opt/telegram/Telegram", size, 0o755)?.as_bytes());
    let mut rest = tar::Builder::new(data);
    // (A builder writes after what is already there.)
    for (path, file) in [
        ("usr/share/applications/telegram-desktop.desktop", LAUNCHER.as_bytes()),
        ("usr/share/icons/hicolor/256x256/apps/telegram.png", ICON),
    ] {
        rest.append(&header(path, file.len(), 0o644)?, file)?;
    }
    let control = format!("Package: telegram-desktop\nVersion: {version}\nArchitecture: amd64\nDepends: {DEPENDS}\n");
    Ok(DebArchive { control: Control::parse(&control), data_tar: rest.into_inner()? })
}

fn header(path: &str, size: usize, mode: u32) -> Result<tar::Header> {
    let mut h = tar::Header::new_gnu();
    h.set_path(path)?;
    h.set_size(size as u64);
    h.set_mode(mode);
    h.set_entry_type(tar::EntryType::Regular);
    h.set_cksum();
    Ok(h)
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    #[test]
    fn only_telegrams_archive_is_taken_for_it() {
        assert_eq!(version("td-setup-linux-x64-7.6.0.tar.xz"), Some("7.6.0"));
        assert_eq!(version("tsetup.5.9.0.tar.xz"), Some("5.9.0"));
        for other in ["zoom_amd64.deb", "tsetup.beta.tar.xz", "other-7.6.0.tar.xz", ""] {
            assert_eq!(version(other), None, "{other}");
        }
    }

    #[test]
    fn the_program_gets_a_launcher_and_an_icon_and_loses_its_updater() {
        let program = vec![7_u8; 1300];
        let mut tar = tar::Builder::new(Vec::new());
        for (path, file) in
            [("Telegram/Updater", &b"old"[..]), ("Telegram/Telegram", &program), ("Telegram/After", b"x")]
        {
            tar.append(&header(path, file.len(), 0o755).unwrap(), file).unwrap();
        }
        let mut xz = Vec::new();
        lzma_rs::xz_compress(&mut tar.into_inner().unwrap().as_slice(), &mut xz).unwrap();

        let deb = open(&xz, "7.6.0", 1 << 20).unwrap();
        assert_eq!((deb.control.package(), deb.control.version()), (Some("telegram-desktop"), Some("7.6.0")));
        assert!(deb.control.depends().iter().flatten().any(|d| d == "zlib1g"), "it did not open without it");
        let mut files = vec![];
        for entry in tar::Archive::new(deb.data_tar.as_slice()).entries().unwrap() {
            let mut entry = entry.unwrap();
            let path = entry.path().unwrap().display().to_string();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            files.push((path, bytes));
        }
        assert_eq!(files.len(), 3, "the updater is gone: {:?}", files.iter().map(|f| &f.0).collect::<Vec<_>>());
        assert_eq!(files[0], ("opt/telegram/Telegram".into(), program));
        assert!(files[1].1.starts_with(b"[Desktop Entry]") && files[2].1.starts_with(b"\x89PNG"));
        assert!(open(b"not an archive", "1", 1 << 20).is_err());
    }
}
