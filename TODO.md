# TODO

What is planned next, in order. Take the first item unless told otherwise.
When an item is done, delete it in the same pull request that does it (the
changelog and the merged pull request are the record). Add new items where
they belong; keep each one short enough to act on.

## Next

1. **Chrome install icon glitch.** While Chrome installs, a settings icon
   shows for a moment before Chrome's own. Reproduce it in the dev VM, find
   where the placeholder comes from (the dock or app list showing the app
   before its icon is in place?) and fix the cause.

2. **Phone link: copy and paste between phone and computer.** Settings,
   Phone: pair a phone over the KDE Connect protocol (free KDE Connect apps
   for Android and iPhone), then switches for the clipboard (computer to
   phone automatic, phone to computer one tap), sending files and phone
   notifications. Same Wi-Fi network only. COSMIC lets an unsandboxed
   system service use the clipboard (wlr/ext data control). Hide the name
   "KDE Connect" from people.

3. **Mac-style trackpad gestures.** Patch cosmic-comp (1.11 has only a
   4-finger swipe for workspaces; 3 fingers are a TODO in its code): 3-finger
   swipe left/right for workspaces, swipe up for the workspace overview,
   pinch for the app library. In Settings, small vector animations of each
   gesture in the theme's colours, like the Trackpad pane on a Mac.

4. **Window buttons and full screen.** Patch libcosmic's header bar (every
   COSMIC app rebuilds): traffic-light buttons on the left for the Mac-like
   style, and a setting "Maximise button: Maximise or Full screen" (Mac-like
   defaults to full screen, the other styles to maximise).

5. **Mac shortcuts.** Mac-like window shortcuts, and an optional key swap so
   Super+C/V copy and paste in every app. Offered with the Mac-like style
   only (it conflicts in terminals and games).

6. **"Also use Mac behaviour?" in Settings, Style.** When the Mac-like style
   is picked, offer items 3 to 5 in one tick (on by default). A behaviour the
   person set themselves stays when the style changes.

7. **COSMIC 1.12.** Released upstream on 20 November 2026; nixpkgs is still
   at 1.11. Wait for nixpkgs or package it ourselves, then carry Iliada's
   COSMIC patches forward.

## To check

- The Welcome window (Setup Assistant) opened at every sign-in in the dev
  VM. Make sure it stops once setup is finished.
- The first sign-in takes 2 to 3 minutes before the bar and dock appear in
  the VM. Check on real hardware.
- On real hardware: the boot menu next to a real Windows (choose it and
  start it), and the Mac-like style's frosted glass with a real graphics
  card.
