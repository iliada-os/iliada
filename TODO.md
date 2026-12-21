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

## Found on a test computer, 19 December 2026

Iliada 0.2.15, Greek, Intel graphics, modest RAM, spinning disk, display
stuck at 1024x768. Seen over SSH, Search queries, the journal,
screenshots, Homer's saved conversations, and a second pass on 20
December that opened Search and Settings on the live desktop. Fix these
before the older "To check" items unless told otherwise.

- **Homer says a page opened when it did not.** After `open_link` he
  wrote that the Google search was in front of the person. Chrome was
  still on a new tab. The default browser is Firefox, and Firefox was
  not even running. The rebuilt VM now opens the named browser and
  waits for its window. Check the same on this PC.

- **Homer cannot read Chrome's window.** `read_ui` on Google Chrome
  returns the frame and an empty child. The accessibility bus agrees:
  Chrome's only child is `/org/a11y/atspi/null`. Everyday Chrome is
  started without `--force-renderer-accessibility` (Homer's own Chrome
  would pass that flag, but that Chrome never starts). He cannot read
  the address bar, so he tries shell commands, waits 120 seconds on a
  second Chrome, then stops: "I stopped because this was taking too
  many steps." On the rebuilt VM, Chromium started with that flag, and
  Homer read the address bar and the page. Check Chrome on this PC.

- **Homer mixes Greek and English.** Asked in English, he answers in
  Greek, or half of each. The rebuilt VM has the new language rule.
  Check a real answer on this PC.

- **Homer asks before using most apps.** Chrome is allowed. Firefox,
  Calculator and the rest still have `controlled_by_homer = ask`, so
  Auto mode and full access still stop for a yes. In Auto, changing a
  permission also always asks.

- **Two Homer windows at once.** The Homer app and the Homer panel
  were both open, and Search listed Homer twice. Opening Homer again
  should bring the one that is already there forward, or the panel
  should be the only extra face.

- **The keyboard layout applet crash still needs a check on this PC.**
  The hide-when-one-layout patch now keeps the same button and only
  blanks its text until two layouts are there. The English VM has one
  layout, and the applet stayed up. This PC has two layouts (`us,gr`).

- **Settings at 1024x768 is cramped.** The sidebar cuts off long Greek
  names. The Homer model blurb wraps a word or two per line, and the
  model menu sits on top of that text. Settings took several seconds
  to appear on this spinning disk. Opening Settings again while it was
  already open brought the same window forward: the double-open lock
  held in this pass. The model menu is now stacked under its
  description. Check that on a small screen with Homer turned on.

- **This monitor gives no EDID, so the desktop is 1024x768.**
  cosmic-comp logs `failed to get EDID for DP-3`. The only modes are
  1024x768 and below; 640x480 is marked preferred. The whole screen,
  icons included, is stretched. Issue #31 (blurry icons at 1080p) is
  still open; tonight's session never reached 1080p. Already under
  To check.

- **The website still offers 0.2.14.** The latest OS is 0.2.15
  (17 December). The site was last updated on 15 December, in the
  separate `iliada-os/website` repo.

- **Still to check on this PC.** Icons looking blurry on a 1080p
  screen (tonight's session never reached 1080p). Window shadows as a
  grid of bright pixels (already under To check). The Files applet
  crash from issue #32 (the applet stayed up). Search feeling late on
  a cold Super press: once the overlay was open, results appeared as
  letters were typed.

## Found on the VM, 20 December 2026

Iliada 0.2.15, English, 1600x1000, on vm-host. Welcome,
Search, Settings, Homer, Files, agora, Applications, Calculator, and
the journal. Same release as the test computer. Fix these with the test computer list.

- **Two Homer windows at once.** The Homer app and the Homer panel
  both open. Escape closes the panel.

- **A notification did not show.** On one boot the first banner
  process logged `Failed to setup panel dbus server I/O error: Broken
  pipe`, and the panel had given up connecting after five seconds.
  The rebuilt VM waits up to a minute, the first banner showed, and
  that error was not in the journal.

- **Settings took a few seconds to appear.** The process was up, then
  the window. Opening Settings again kept one window.

- **This VM cannot change the language.** `/etc/iliada` has no
  `flake.nix`, so `iliada language el` fails with a git fetch error.
  A real computer can still be used for a full Greek desktop.

Still for a real computer: Intel shadows, 1024x768 with no EDID, the spinning
disk, the keyboard applet with two layouts, and a Greek top bar.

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

- Notification banners in the dev VM: one earlier boot showed none
  until the banner program restarted. Later boots showed them, including
  after look ran again. Watch the next real login.

- Search: letters typed within a few milliseconds of Super still reach
  the window behind, because the panel's surface does not exist yet (at
  a person's pace they now arrive). Keep one surface for the panel,
  shrunk to a pixel without the keyboard when hidden, and grow it on
  Super (set_size, set_layer, set_keyboard_interactivity).

- Start-up on a PC with a spinning disk: the sign-in screen comes 42 s
  after power on. cosmic-greeter-daemon takes 9 s to start and greetd
  waits for it; the initrd takes 13 s. See what both wait for.

- Files in Greek: the standard folders keep English names (Desktop,
  Documents, Downloads) and "0 items" is not translated; a Mac shows
  them in the system's language.

- Firefox from agora stays in English on a Greek system: Mozilla's build
  has only en-US. Add the person's language pack when building it.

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
- An app's data stays in the Trash if the app comes back and is opened
  within a few seconds (before iliada-appd's next check): the app makes a
  new, empty data folder, and appd only brings the data back when there
  is none. Seen in the dev VM after a launch test replaced VLC. Bring it
  back when the new folder is still nearly empty, or check on install.

- A monitor on VGA may not tell the computer its resolution (no EDID), and
  then the only choices are 1024x768 and below, stretched and blurry on
  the monitor. Let Settings, Displays offer the usual resolutions for such
  a monitor, and keep the one picked if the screen shows it.
