# TODO

What is planned next, in order. Take the first item unless told otherwise.
When an item is done, delete it in the same pull request that does it (the
changelog and the merged pull request are the record). Add new items where
they belong; keep each one short enough to act on.

## Next

1. **Phone link: copy and paste between phone and computer.** Settings,
   Phone: pair a phone over the KDE Connect protocol (free KDE Connect apps
   for Android and iPhone), then switches for the clipboard (computer to
   phone automatic, phone to computer one tap), sending files and phone
   notifications. Same Wi-Fi network only. COSMIC lets an unsandboxed
   system service use the clipboard (wlr/ext data control). Hide the name
   "KDE Connect" from people.

2. **Settings opens twice.** Opening Settings while it is open makes a
   second window (seen on real hardware). It should bring the open window
   to the front instead.

3. **Laggy on a 4 GB computer (an HP tower).** Find the cause from a
   hardware report (`iliada report`) and fix it: memory use of Iliada's own
   services, graphics, swap.

4. **Mac-style trackpad gestures.** Patch cosmic-comp (1.11 has only a
   4-finger swipe for workspaces; 3 fingers are a TODO in its code): 3-finger
   swipe left/right for workspaces, swipe up for the workspace overview,
   pinch for the app library. In Settings, small vector animations of each
   gesture in the theme's colours, like the Trackpad pane on a Mac.

5. **Window buttons and full screen.** Patch libcosmic's header bar (every
   COSMIC app rebuilds): traffic-light buttons on the left for the Mac-like
   style, and a setting "Maximise button: Maximise or Full screen" (Mac-like
   defaults to full screen, the other styles to maximise).

6. **Mac shortcuts.** Mac-like window shortcuts, and an optional key swap so
   Super+C/V copy and paste in every app. Offered with the Mac-like style
   only (it conflicts in terminals and games).

7. **"Also use Mac behaviour?" in Settings, Style.** When the Mac-like style
   is picked, offer items 4 to 6 in one tick (on by default). A behaviour the
   person set themselves stays when the style changes.

8. **COSMIC 1.12.** Released upstream on 20 November 2026; nixpkgs is still
   at 1.11. Wait for nixpkgs or package it ourselves, then carry Iliada's
   COSMIC patches forward.

## To check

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
