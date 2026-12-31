# COSMIC Settings in plain words, in English and Greek. Run in its source,
# after the patches. A message that is no longer there stops the build, so a
# new COSMIC version cannot bring the old words back unnoticed.
set -e

# say <language> <message> <words>: a message of its own line
say() {
  f=i18n/$1/cosmic_settings.ftl
  grep -q "^$2 = " "$f" || { echo "plain-words: no $2 in $1" >&2; exit 1; }
  sed -i "s|^$2 = .*|$2 = $3|" "$f"
}
# part <language> <message> <part> <words>: a line under a message
part() {
  f=i18n/$1/cosmic_settings.ftl
  sed -n "/^$2 =/,/^[a-z]/p" "$f" | grep -q "^ *\\.$3 = " \
    || { echo "plain-words: no $2.$3 in $1" >&2; exit 1; }
  sed -i "/^$2 =/,/^[a-z]/s|^\( *\)\.$3 = .*|\1.$3 = $4|" "$f"
}

say en xdg-entry-panel-comment "The bar with the clock, the menus and the status icons"
say el xdg-entry-panel-comment "Η γραμμή με το ρολόι, τα μενού και τα εικονίδια κατάστασης"
say en xdg-entry-dock-comment "Your apps at the edge of the screen"
say el xdg-entry-dock-comment "Οι εφαρμογές σας στην άκρη της οθόνης"
say en xdg-entry-appearance-comment "Light or dark, and the colors of windows and buttons"
say el xdg-entry-appearance-comment "Φωτεινή ή σκούρα εμφάνιση και τα χρώματα των παραθύρων και των κουμπιών"
say en xdg-entry-startup-apps-comment "Apps that open when you sign in"
say el xdg-entry-startup-apps-comment "Εφαρμογές που ανοίγουν όταν συνδέεστε"
say en xdg-entry-x11-applications "Older apps"
say el xdg-entry-x11-applications "Παλαιότερες εφαρμογές"
say en xdg-entry-x11-applications-comment "Size, screen and shortcuts for apps made for the older X11 system"
say el xdg-entry-x11-applications-comment "Μέγεθος, οθόνη και συντομεύσεις για εφαρμογές του παλαιότερου συστήματος X11"
say en legacy-applications "Older apps"
say el legacy-applications "Παλαιότερες εφαρμογές"
part en bluetooth disabled "Bluetooth is off"
part el bluetooth disabled "Το Μπλουτούθ είναι ανενεργό"
part en bluetooth inactive "Bluetooth is off"
part el bluetooth inactive "Το Μπλουτούθ είναι ανενεργό"
part en bluetooth unknown "Bluetooth could not be turned on. This computer may not have it."
part el bluetooth unknown "Το Μπλουτούθ δεν μπόρεσε να ενεργοποιηθεί. Ίσως αυτός ο υπολογιστής δεν το διαθέτει."

# The things on the bar and the dock: "items", not "applets".
sed -i -E '/keywords/! { / = /{ s/( = .*)\bapplets\b/\1items/g; s/( = .*)\bApplets\b/\1Items/g; s/( = .*)\bapplet\b/\1item/g; }; }' i18n/en/cosmic_settings.ftl
sed -i -E '/keywords/! { s/( = .*)μικροεφαρμογών/\1στοιχείων/; s/( = .*)μικροεφαρμογής/\1στοιχείου/; s/( = .*)μικροεφαρμογές/\1στοιχεία/; s/( = .*)Μικροεφαρμογές/\1Στοιχεία/; s/( = .*)Μικροεφαρμογή/\1Στοιχείο/; }' i18n/el/cosmic_settings.ftl

sed -i 's/^\( *\.applet = \)Toggle magnifier.*/\1Show the magnifier switch in the bar/' i18n/en/cosmic_settings.ftl
say el place-here "Τοποθετήστε τα στοιχεία εδώ"
say en date-time-applet-settings-title "Clock"
say el date-time-applet-settings-title "Ρολόι"
say en date-time-applet-settings-label "Clock settings"
say el date-time-applet-settings-label "Ρυθμίσεις ρολογιού"

# Mac shortcuts (cosmic-settings-mac-shortcuts.patch): ⌘ works in apps by
# itself, so what is left is a choice about the keys.
part en mac-shortcuts desc "⌘C copies, ⌘V pastes, ⌘N opens and ⌘W closes, in every app. ⌘Space searches, ⌘⇧3 and ⌘⇧4 take screenshots, F3 or Ctrl+Up shows the workspaces and Ctrl+Left or Right moves between them. ⌘ is the Windows key on most keyboards."
part el mac-shortcuts desc "Το ⌘C αντιγράφει, το ⌘V επικολλά, το ⌘N ανοίγει και το ⌘W κλείνει, σε κάθε εφαρμογή. Το ⌘Space κάνει αναζήτηση, τα ⌘⇧3 και ⌘⇧4 τραβούν στιγμιότυπα, το F3 ή το Ctrl+Πάνω δείχνει τους χώρους εργασίας και το Ctrl+Αριστερά ή Δεξιά μετακινεί ανάμεσά τους. Στα περισσότερα πληκτρολόγια το ⌘ είναι το πλήκτρο Windows."
part en mac-shortcuts command-as-control "Swap the ⌘ and Ctrl keys"
part el mac-shortcuts command-as-control "Εναλλαγή των πλήκτρων ⌘ και Ctrl"
part en mac-shortcuts command-as-control-desc "The Ctrl key works as ⌘, and ⌘ as Ctrl. In a terminal, ⌘C then stops what is running."
part el mac-shortcuts command-as-control-desc "Το πλήκτρο Ctrl λειτουργεί ως ⌘ και το ⌘ ως Ctrl. Σε τερματικό, το ⌘C τότε σταματά ό,τι εκτελείται."

# One name for Bluetooth in Greek (search still finds "Bluetooth").
sed -i '/keywords = /!s/Bluetooth/Μπλουτούθ/g' i18n/el/cosmic_settings.ftl
if grep -v 'keywords = ' i18n/el/cosmic_settings.ftl | grep -q Bluetooth; then exit 1; fi
