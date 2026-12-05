# TODO

What is planned next, in order. Take the first item unless told otherwise.
When an item is done, delete it in the same pull request that does it (the
changelog and the merged pull request are the record). Add new items where
they belong; keep each one short enough to act on.

## Next

1. **Still slow on a 4 GB computer with a spinning disk.** What is left
   after 0.2.11 and the next release: issue #33 (the login screen's start,
   two people logged in at once). Check on the same computer first.

2. **Mac-style window buttons in the other apps.** COSMIC's apps have them
   with the Mac-like style. Chrome and GTK apps draw their own buttons:
   set GNOME's button layout (`close,minimize,maximize:`) with the style.
   Older (X11) apps get their title bar from cosmic-comp, which builds an
   older libcosmic than the apps: patch it too.

3. **Mac shortcuts.** Mac-like window shortcuts, and an optional key swap so
   Super+C/V copy and paste in every app. Also Mission Control's keys: F3
   and Ctrl+Up for the workspace overview, Ctrl+Left/Right to move between
   workspaces, Ctrl+Down for the app's windows. Offered with the Mac-like
   style only (they conflict in terminals, games and text editing).

4. **"Also use Mac behaviour?" in Settings, Style.** When the Mac-like style
   is picked, offer item 3, the full-screen maximize button (Settings,
   Desktop, Window management) and the Mac-style gestures (Settings,
   Touchpad) in one tick (on by default). A behaviour the person set
   themselves stays when the style changes (for now picking a style always
   sets the full-screen button).

5. **COSMIC 1.12.** Released upstream on 20 November 2026; nixpkgs is still
   at 1.11. Wait for nixpkgs or package it ourselves, then carry Iliada's
   COSMIC patches forward.

6. **Phone link, more.** Send files both ways and show the phone's
   notifications on the computer (the KDE Connect share and notification
   packets), each with its own switch in Settings, Phone.

7. **Homer's controls for other AI apps (MCP).** Offer what Homer can do
   with apps (read and use windows, Chrome, the screen) to AI apps the
   person chooses, as an MCP server, through the same gate: per-app
   answers, a yes before anything that sends or deletes, the Stop key, the
   banner and the log. Off until the person turns it on in Settings, Homer.

## To check

- Mac-style gestures on a real trackpad: three fingers sideways and up, a
  pinch, and swiping down to close the overview. Tried so far with a
  virtual touchpad in the dev VM.

- Settings, Updates, Test updates looks for a `testing` pre-release on
  GitHub, and there is none: `scripts/publish-testing.sh` makes one by
  hand with the catalog key, but nothing runs it. Run it from a workflow
  on `main` (the key is already a secret for releases) or hide the switch.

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
