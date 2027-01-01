# TODO

What is planned next, in order. Take the first item unless told otherwise.
When an item is done, delete it in the same pull request that does it (the
changelog and the merged pull request are the record). Add new items where
they belong; keep each one short enough to act on.

## Next

1. **Ask for a restart only when one is needed.** An update is applied
   while the computer runs, but Settings and `iliada system update` always
   say "Restart to finish". Compare the version that is running with the
   new one and say what is left: nothing, reopen Iliada's apps, sign out
   (the desktop changed), or restart (kernel, drivers or core system parts
   changed). Unit test each case, and check in the VM that nothing old
   keeps running when it says nothing is left.

2. **"Try it in a virtual machine" on the website.** The ready-to-run disk
   image (`utm-image`) has to be built with Nix today. Build it with each
   release, for x86-64 and Apple Silicon, upload it next to the installer
   with a checksum, and offer it on iliada-os.com with short steps. Check
   the storage it takes (10 GB free on R2, and nothing is deleted), and
   start the published image and update it before offering it.

3. **Homer asks before every permission change, even in Auto.** Using apps
   no longer asks with full access. Decide whether a change of permission
   should: the question is there so that an email or a web page Homer reads
   cannot talk him into giving an app more freedom.

4. **The desktop still feels late.** Search on a cold Super press,
   Settings taking several seconds to appear, the first sign-in, and a
   4 GB computer with a spinning disk (issue #33: the login screen's
   start, two people logged in at once).
   Measured on such a computer with 0.2.23, other apps open: Settings and
   Files each took more than 8 seconds to show a window the first time,
   then about 1 second; the other apps 0.5 to 1.7 seconds. The sign-in
   screen's service started 45 seconds after the start: it waits for
   NetworkManager (9.6 seconds), which it does not need, and for
   `cosmic-greeter-daemon` (11.9 seconds, next to everything else that
   starts then).

5. **Blurry icons, and a screen stuck at 1024x768.** Issue #31: icons
   look blurry on a 1080p screen. Search and Applications in the dock
   were made sharp in 0.2.16; check the rest. A monitor that gives no
   EDID only offers 1024x768 and below, and the whole screen is
   stretched. The website screenshots still look soft.

6. **Small screens.** Settings at 1024x768 cuts off long Greek names in
   the sidebar. agora's sidebar takes almost half the window, and an
   app's card wraps its text a word per line.

7. **Search should feel automatic.** Letters typed as soon as Super is
   pressed still reach the window behind. Search should take those
   letters, and results should appear as they are typed.

8. **Keep the website on the latest release.** After a release, the
   download on iliada-os.com should match it the same day, in the
   separate `iliada-os/website` repo. Replace the screenshots with sharp
   ones from the current desktop.

9. **COSMIC 1.12.** Released upstream on 20 November 2026; nixpkgs is still
   at 1.11. Wait for nixpkgs or package it ourselves, then carry Iliada's
   COSMIC patches forward.

10. **Phone link, more.** Send files both ways and show the phone's
   notifications on the computer (the KDE Connect share and notification
   packets), each with its own switch in Settings, Phone.

11. **Homer's controls for other AI apps (MCP).** Offer what Homer can do
    with apps (read and use windows, Chrome, the screen) to AI apps the
    person chooses, as an MCP server, through the same gate: per-app
    answers, a yes before anything that sends or deletes, the Stop key, the
    banner and the log. Off until the person turns it on in Settings, Homer.

13. **Error reports, if the person agrees.** Asked once in the Setup
    Assistant, off until then, changeable in Settings, Privacy. When an
    app or part of the system crashes, send what crashed, the version and
    the last error lines, without names, paths or addresses.

14. **Security tools, a pack.** A "Security tools" choice in the Setup
    Assistant's software step and in agora, off by default, with one line
    on what they are for: nmap, Wireshark, Metasploit, Burp Suite, sqlmap,
    hashcat, John the Ripper, aircrack-ng, Ghidra (all in nixpkgs).

15. **Backup without a GitHub account.** To a backup server of our own, kept
    in its own repository. Waits for that server.

16. **Homer does everything through the apps' own controls.** He already
    reads and presses things by name in most apps, drives a Chrome window of
    his own, and uses the person's own Chrome through an extension. What is missing, in this order:
    - Files, Text Editor, Photos, Media Player and Settings say what they
      can do (`docs/app-intents.md`).
    - Apps can bring their own controls over MCP (ADR 0012), but no app in
      agora has them built in (looked in December 2026: LibreOffice, GIMP,
      Inkscape, Firefox, Thunderbird and Shotcut have add-ons by others
      only). Apps in agora can bring actions in their recipe (`[[intent]]`):
      publish LibreOffice's "Save as PDF", then add more from the apps' own
      command lines (pictures with GIMP and Inkscape, films with HandBrake),
      then our own controls for LibreOffice's open document. Bitwarden's official server
      stays out: passwords do not go to a model.
    - Answer an app that asks the person something over MCP, and pass on the
      pictures it answers with.
    - Firefox: the extension is ready for it, but Firefox only installs what
      Mozilla has signed, which needs an account there.
    - Contacts and Calendar (`apps/iliada-people`): keep both the same as
      the phone's or an account's, and change an event that is there (today
      it is removed and added again).
    Reading and opening is done at once. Sending, paying, deleting and
    sharing ask first, as a web page or an email may try to give orders.

17. **Antigravity, from its maker.** Google gives no address that always leads
    to the newest Linux version, so the app could not be kept updated. Read
    the version from its download page, or wait for such an address. The same
    for VS Code and Codex on ARM computers, which their makers have.

18. **Programs downloaded in an editor's terminal.** Tools added with `iliada
    tool add` work there. A compiler that downloads itself (rustup, nvm) may
    not find the usual system libraries.
    `code .` and `cursor .` do not work there either: the shell has no such
    command, and the editor cannot start without its own libraries.

19. **The terminal commands in Greek.** `iliada install`, `iliada permissions`
    and the rest, with their help, are English only. The apps are not.

## To check

- When a program of the session (`cosmic-settings-daemon`, which handles the
  volume and brightness keys) is closed on purpose, nothing starts it again
  until the next sign-in. After a crash the session does start it again, but
  waits twice as long each time and never counts from zero again (`launch-pad`:
  `!ret.success()` and `ExponentialBackoff`). Restart it in both cases while
  the session runs, and limit the wait.
- A file outside the folders an app may use opens in a second copy of the
  app when one is open already (LibreOffice, Firefox). Hand it over through
  the document portal (`/run/user/<id>/doc/by-app/<app>`), so the open copy
  gets it.
- The clock once ignored a click right after three notifications came in.
  It did not happen again; keep an eye on it.
- Apps written only in JavaScript or Python (Weather, Sound Recorder,
  Drawing, Foliate) are packaged without what runs them: the app builder
  follows an app's dependencies only when it has compiled programs of its
  own (`needs_more` in `iliada-ingest`), also with `full_closure`. It should
  start from the script's interpreter and bring the libraries its typelibs
  name.
- A camera app for agora: Cheese opens in the sandbox, but nobody has taken
  a picture with it yet (needs a computer with a camera). OBS Studio
  opens, but it would need the desktop portal to record the screen, and its
  launcher doesn't say it uses the internet, so it gets none and can't stream.
- Before the next release: open Discord from agora in a test computer. It is
  in the list of apps from their makers, but nobody has seen it open there.
- More of the apps people use most, from their makers: Brave, Microsoft Edge,
  Vivaldi, Opera, ONLYOFFICE, Viber, Element, 1Password, Proton Mail. All have
  an address or a list that can be followed for updates; each needs a try in
  its sandbox. Telegram comes as a `.tar.xz`, which iliada-ingest cannot read.
- Slack from its maker: it builds, but never shows a window in its sandbox
  (with and without the graphics card; it stops after "Starting Sentry").
- Discord and Zoom from their makers, as agora offers Google Chrome. Both
  can be packaged, but neither opens: Discord downloads its real app on the
  first start, and that one misses libraries (`libnspr4.so`); Zoom quits
  with no message. They work in the browser meanwhile.

- LibreOffice stays light in dark mode: it picks its dark icons only when
  the desktop portal says it is dark, and apps cannot reach the portal. A
  filtered bus with only the portal's settings would fix it, and let open
  apps follow a change of mode at once.

- GIMP's script effects (Filters, Decor, and the older drop shadow) are
  missing: its scripts do not load in the sandbox ("unbound variable:
  script-fu-register-filter"). Its Python effects need Python, which the
  app does not bring.

- An app installed while Applications is open does not show up in it until
  it is opened again.

- Homer's small panel has a doubled outline at its corners in the Mac-like
  style: his own rounded edge and the window's do not match.

- agora's cards in a narrow window, and the Welcome page's cards, wrap an
  app's name over two lines.

- After picking Classic, the old dock stays above the taskbar for some
  seconds before it goes.

- Homer cannot read COSMIC's own apps (Text Editor, Files), as they do not
  describe their windows. He needs the whole screen for them, which he asks
  for once.

- After 0.2.16, on a real Greek desktop: Homer opens the browser that
  was named and says a page is open only when it is; Homer can read
  Chrome; Homer answers in the language of the latest message; the
  keyboard layout indicator stays up with two layouts; Search and
  Applications in the dock are sharp; a Greek top bar.

- Windows on a PC with Intel graphics have a dotted halo around them
  where their shadow should be (agora, Chrome, Calculator). Probably the
  same buffer-age trouble the panel had; check cosmic-comp's shadows.

- On a real PC with Intel graphics at 1024x768, a window's shadow shows
  as a grid of single bright pixels, 4 pixels apart and about half again
  as bright as the wallpaper, up to about 80 pixels around every window
  (COSMIC's own apps too, so it is the compositor, not GTK). The VM does
  not show it. The 4 pixel grid looks like something drawn at a quarter
  size, not the shadow shader (shadow.frag is smooth). Try a nested
  cosmic-comp with the shadow turned off, then with blur off.

- An app that wants several folders asks one after another before its
  window opens (VLC: Music, then Videos). Ask once, listing them, with
  one answer for all and a way to choose each.

- Notification banners: 0.2.16 waits for a slow first sign-in. Watch
  the next real login.

- Start-up on a PC with a spinning disk: the sign-in screen comes 42 s
  after power on. cosmic-greeter-daemon takes 9 s to start and greetd
  waits for it; the initrd takes 13 s. See what both wait for.

- Files in Greek: the standard folders keep English names (Desktop,
  Documents, Downloads); a Mac shows them in the system's language.
- Firefox from agora stays in English on a Greek system: Mozilla's build
  has only en-US. Add the person's language pack when building it.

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

- VLC: the published build (3.0.23) opens its window, on a real PC and in
  the dev VM. Debian's security update 3.0.24 (two fixes for crafted
  media) built its Qt window without Wayland, so in the sandbox, which
  gives apps no X11, it falls back to its text mode and exits. The catalog
  keeps 3.0.23 until VLC can open again: that also holds back build 2
  (its icon and name in Applications and the dock; the apps repo's recipe
  already says build 2). Ways out: give one app X11 through its own
  Xwayland inside the sandbox, or a player that speaks Wayland. Welcome
  no longer offers VLC. Put a player back in Welcome's picks once one
  works. A Celluloid recipe (mpv, Wayland) is on the apps repo's
  `celluloid` branch: it starts, shows its window with its own dock icon
  and plays sound with the time moving, but the picture stays black in
  the dev VM (software graphics; GTK's renderers and desktop GL made no
  difference). On a real PC with Intel graphics, with the linux-dmabuf
  fix, it opens and plays but the picture is black too, so it is not the
  VM: look at how mpv draws into GTK in the sandbox (it logs "VA error:
  wayland: failed to get DRM device from device ID").

- Adding a person in Settings took about 30 seconds in the dev VM with no
  sign of progress: show that it is working. Check the time on real
  hardware.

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
  Issue #30: Homer cannot open Google Docs.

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

- The development VM cannot change the language: `/etc/iliada` has no
  `flake.nix`, so `iliada language el` fails with a git fetch error.

- The Files applet crash from issue #32: the applet stayed up in the last
  pass. Watch it on a real computer.

- Panel applets render without the GPU (issue #32).

- Text Editor's window title stays "New document" after the document is
  saved under a name.

- The network menu shows "IPv4 address", which most people do not need.
  Put it behind the network's details in Settings.

- Settings, going to a page by a shortcut or a menu can leave the chosen
  page out of view in the sidebar.

- The dock is hard to see over a dark full-screen window. Give it a thin
  light edge.

- Renaming the computer: COSMIC's own field did nothing on Iliada and is
  gone. Add one to Settings, About that changes Iliada's configuration.

- In the Mac-like style, VS Code, Cursor and other apps made with Electron draw
  their own window buttons, on the right and grey.

- Chromium, and so probably Google Chrome, opens a little smaller each time it
  is started (about 12 points narrower and 22 shorter): it saves its size
  without its frame.

- Classic: on a screen up to 1600 wide some icons of the taskbar go behind
  "•••". Smaller icons, or the apps on the left.

- Full screen as on a Mac: the window gets a workspace of its own, next to
  the one it came from, and goes back when it leaves. Today it stays in its
  workspace, so an app opened next appears on top of it, without the
  wallpaper.
- Document Reader: ask for the password of a locked PDF, and say "Fit to
  window" in Greek too (its zoom list is only in English).
- At sign-in on a slow computer the dock comes up in pieces: first the
  Applications icon alone, then it widens for the rest. Show it once it
  is whole.
- Opening a file shows nothing while its app starts. Let the app's icon hop
  in the dock, as when it is opened from there.
