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

- Windows on a PC with Intel graphics have a dotted halo around them
  where their shadow should be (agora, Chrome, Calculator). Probably the
  same buffer-age trouble the panel had; check cosmic-comp's shadows.

- agora at 1024x768: the sidebar takes almost half the window and an
  app's card wraps its text a word per line. Collapse the sidebar or
  stack the card on narrow windows.

- An app that wants several folders asks one after another before its
  window opens (VLC: Music, then Videos). Ask once, listing them, with
  one answer for all and a way to choose each.

- agora's Installed page has no way to remove an app (only Open): it is
  done by moving the app to the Trash from Applications in Files, which
  few people will guess. Add Remove there (to the Trash, so it can be
  put back).

- Notification banners in the dev VM show for a while, then stop: they
  reach COSMIC's banner program (it logs each) and none is drawn, even
  sent to it directly. On a real PC they show. A lead: it holds new
  banners while the last one has no size yet (push_notification's
  pending_notifications), so one that never gets a size would hold all.

- Search: letters typed within a few milliseconds of Super still reach
  the window behind, because the panel's surface does not exist yet (at
  a person's pace they now arrive). Keep one surface for the panel,
  shrunk to a pixel without the keyboard when hidden, and grow it on
  Super (set_size, set_layer, set_keyboard_interactivity).

- Search on a Greek system: Greek words find nothing ("ρυθμίσεις" should
  find Settings, "υπολογ" Calculator), and results show English names
  (Settings, Dark Mode). Match and show the names in the person's
  language, and keep the English ones as keywords. Answers take under 1
  ms, so there is room.

- GNOME's Text Editor left the catalog (one Text Editor), but agora's and
  the iliada command's "Not in agora yet" list still offers to build it
  from Debian ("text editor"). Leave out of that list the Debian apps
  that do what an app Iliada comes with does, under the same name.

- Start-up on a PC with a spinning disk: the sign-in screen comes 42 s
  after power on. cosmic-greeter-daemon takes 9 s to start and greetd
  waits for it; the initrd takes 13 s. See what both wait for.

- Files in Greek: the standard folders keep English names (Desktop,
  Documents, Downloads) and "0 items" is not translated; a Mac shows
  them in the system's language.

- Firefox from agora stays in English on a Greek system: Mozilla's build
  has only en-US. Add the person's language pack when building it.

- On a real Intel PC (HD 530) at 1024x768, a window's shadow shows as a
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
- VLC: the published build (3.0.23) opens its window, on a real PC and in
  the dev VM. Debian's security update 3.0.24 (two fixes for crafted
  media) built its Qt window without Wayland, so in the sandbox, which
  gives apps no X11, it falls back to its text mode and exits. The catalog
  keeps 3.0.23 until VLC can open again: that also holds back build 2
  (its icon and name in Applications and the dock; the apps repo's recipe
  already says build 2). Ways out: give one app X11 through its own
  Xwayland inside the sandbox, or a player that speaks Wayland. Welcome
  no longer offers VLC. Put a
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
- Celluloid asked three questions in a row before its first window
  (camera, Music, Videos). Ask about all of an app's folders at once, or
  only when it first opens one.
- A trashed app in Files shows its size as "1 item".
- Homer's own window is in English only: its words are written in the
  code, not in the translation files (Greek is missing).
- Opening an app that is already open, from Search (a Settings page while
  Settings is behind other windows), may leave it behind: Search's
  actions run in iliada-searchd, with no activation token. Check, and let
  the Search window ask for one.
- The "Allow apps to take screenshots?" dialog shows a blank app icon.

- A monitor on VGA may not tell the computer its resolution (no EDID), and
  then the only choices are 1024x768 and below, stretched and blurry on
  the monitor. Let Settings, Displays offer the usual resolutions for such
  a monitor, and keep the one picked if the screen shows it.
