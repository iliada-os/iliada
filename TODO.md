# TODO

What is planned next, in order. Take the first item unless told otherwise.
When an item is done, delete it in the same pull request that does it (the
changelog and the merged pull request are the record). Add new items where
they belong; keep each one short enough to act on.

## Next

1. **Still slow on a 4 GB computer with a spinning disk.** What is left
   after 0.2.11 and the next release: issue #33 (the login screen's start,
   two people logged in at once). Check on the same computer first.

2. **COSMIC 1.12.** Released upstream on 20 November 2026; nixpkgs is still
   at 1.11. Wait for nixpkgs or package it ourselves, then carry Iliada's
   COSMIC patches forward.

3. **Phone link, more.** Send files both ways and show the phone's
   notifications on the computer (the KDE Connect share and notification
   packets), each with its own switch in Settings, Phone.

4. **Homer's controls for other AI apps (MCP).** Offer what Homer can do
   with apps (read and use windows, Chrome, the screen) to AI apps the
   person chooses, as an MCP server, through the same gate: per-app
   answers, a yes before anything that sends or deletes, the Stop key, the
   banner and the log. Off until the person turns it on in Settings, Homer.

5. **Send feedback.** In Settings, About and through Homer ("this is
   broken"): a short text, and if the person agrees, the recent error log
   with names and paths taken out. A small service receives it (a
   Cloudflare Worker next to the website) and files a private issue.

6. **Error reports, if the person agrees.** Asked once in the Setup
   Assistant, off until then, changeable in Settings, Privacy. When an
   app or part of the system crashes, send what crashed, the version and
   the last error lines, without names, paths or addresses.

7. **Security tools, a pack.** A "Security tools" choice in the Setup
   Assistant's software step and in agora, off by default, with one line
   on what they are for: nmap, Wireshark, Metasploit, Burp Suite, sqlmap,
   hashcat, John the Ripper, aircrack-ng, Ghidra (all in nixpkgs).

## To check

- Search on a Greek system: Greek words find nothing ("ρυθμίσεις" should
  find Settings, "υπολογ" Calculator), and results show English names
  (Settings, Dark Mode). Match and show the names in the person's
  language, and keep the English ones as keywords. Answers take under 1
  ms, so there is room.

- Search: "100 usd in eur" (currency and units, as on a Mac) only offers
  Homer and the web; "text" lists Text Editor twice.

- Start-up on a PC with a spinning disk: the sign-in screen comes 42 s
  after power on. cosmic-greeter-daemon takes 9 s to start and greetd
  waits for it; the initrd takes 13 s. See what both wait for.

- Files in Greek: the standard folders keep English names (Desktop,
  Documents, Downloads) and "0 items" is not translated; a Mac shows
  them in the system's language.

- GNOME apps (Calculator, Text Editor) stay in English when the system is
  in Greek: LANG is el_GR.UTF-8 and the app has its Greek .mo files, but
  its Debian root has no compiled locale (no usr/lib/locale), so glibc
  falls back to C. Build the locales the system uses into each app root,
  or bind the host's locale archive into the sandbox.

- On a real PC with Intel graphics at 1024x768, a window's shadow shows as a
  grid of single bright pixels, 4 pixels apart and about half again as
  bright as the wallpaper, up to about 80 pixels around every window
  (COSMIC's own apps too, so it is the compositor, not GTK). The VM does
  not show it. The 4 pixel grid looks like something drawn at a quarter
  size, not the shadow shader (shadow.frag is smooth). Try a nested
  cosmic-comp on that PC with the shadow turned off, then with blur off.

- Mac shortcuts: Ctrl+Down (the app's windows, as Mission Control's App
  Exposé) needs a view COSMIC does not have. The Keyboard shortcuts lists
  do not show the Mac set yet, and with ⌘ as Control a terminal's copy is
  still Ctrl+Shift+C (⌘⇧C).

- An older (X11) app in full screen has no title bar, so only the keyboard
  shortcut brings it back. As on a Mac, show its title bar when the
  pointer reaches the top of the screen.

- Mac-style gestures on a real trackpad: three fingers sideways and up, a
  pinch, and swiping down to close the overview. Tried so far with a
  virtual touchpad in the dev VM.

- Settings, Updates, Test updates looks for a `testing` pre-release on
  GitHub, and there is none: `scripts/publish-testing.sh` makes one by
  hand with the catalog key, but nothing runs it. Run it from a workflow
  on `main` (the key is already a secret for releases) or hide the switch.

- After a change of style, a full-screen window sits under the top bar and
  dock until clicked (seen in the dev VM). COSMIC draws the bars over a
  full-screen window that does not have the keyboard; find what takes it
  when the panels restart (`src/shell/focus/order.rs` in cosmic-comp).
- Google Chrome shows a plain globe in Welcome before it is installed: the
  catalog has no icon for apps built from their maker's download.
- VLC in the catalog opens no window: it falls back to its text mode,
  because VLC 3 draws its window through X11, which apps do not get. The
  published VLC has the same problem; Welcome no longer offers it. Put a
  player back in Welcome's picks once one works. A Celluloid recipe (mpv, Wayland)
  is on the apps repo's `celluloid` branch: it starts, shows its window
  with its own dock icon and plays sound with the time moving, but the
  picture stays black in the dev VM (software graphics; GTK's renderers
  and desktop GL made no difference). On a real PC with Intel graphics,
  with the linux-dmabuf fix, it opens and plays but the picture is black
  too, so it is not the VM: look at how mpv draws into GTK in the sandbox
  (it logs "VA error: wayland: failed to get DRM device from device ID").
- Adding a person in Settings took about 30 seconds in the dev VM with no
  sign of progress: show that it is working. Check the time on real
  hardware.

- The Welcome window (Setup Assistant) opened at every sign-in in the dev
  VM. Make sure it stops once setup is finished.
- The first sign-in takes 2 to 3 minutes before the bar and dock appear in
  the VM. Check on real hardware.
- In the dev VM, a band of coloured specks shows on either side of the
  dock (with solid bars too, so not the frosted glass). Probably the VM's
  software rendering; check on real hardware.
- On real hardware: the boot menu next to a real Windows (choose it and
  start it), and the Mac-like style's frosted glass with a real graphics
  card.
- The phone link with a real phone (Android and iPhone): pairing from
  either side, the clipboard both ways, and finding the computer again
  after the phone sleeps. Tested so far against KDE Connect's own desktop
  daemon only.
- Homer with a real model on everyday tasks: write a paragraph in a new
  LibreOffice Writer document, add a line to a Google Doc (signed in),
  fill a web form. His hands were tested without a model in the dev VM.
- A permission question in Greek still gives its reason in English: the
  reasons come from the app's recipe ("To open and save files in your
  Music folder.") or a fallback ("The app is able to use this but didn't
  say why."). Translate the fallback and the folder reasons.
- Celluloid asked three questions in a row before its first window
  (camera, Music, Videos). Ask about all of an app's folders at once, or
  only when it first opens one.
- Settings, Privacy has two rows titled "Clipboard history" one above the
  other (the switch and its explanation).
- In agora, the note about permissions runs under the scrollbar.
- A trashed app in Files shows its size as "1 item".
- The "Allow apps to take screenshots?" dialog shows a blank app icon.

- A monitor on VGA may not tell the computer its resolution (no EDID), and
  then the only choices are 1024x768 and below, stretched and blurry on
  the monitor. Let Settings, Displays offer the usual resolutions for such
  a monitor, and keep the one picked if the screen shows it.
