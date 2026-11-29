# TODO

What is planned next, in order. Take the first item unless told otherwise.
When an item is done, delete it in the same pull request that does it (the
changelog and the merged pull request are the record). Add new items where
they belong; keep each one short enough to act on.

## Next

1. **Settings opens twice.** Opening Settings while it is open makes a
   second window (seen on real hardware). It should bring the open window
   to the front instead.

2. **Laggy on a 4 GB computer (an HP tower).** Find the cause from a
   hardware report (`iliada report`) and fix it: memory use of Iliada's own
   services, graphics, swap.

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

8. **Phone link, more.** Send files both ways and show the phone's
   notifications on the computer (the KDE Connect share and notification
   packets), each with its own switch in Settings, Phone.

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
- The phone link with a real phone (Android and iPhone): pairing from
  either side, the clipboard both ways, and finding the computer again
  after the phone sleeps. Tested so far against KDE Connect's own desktop
  daemon only.
