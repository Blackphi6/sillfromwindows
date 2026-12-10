# Accessibility: Sill for Windows (W-28)

What the code does, what was measured from Linux, and what still needs a real
Windows machine with Narrator. Written 2026-12-10 (branch `remaining-units`).

## In code

- **Names and roles (AccessKit → UI Automation).** eframe is built with its
  `accesskit` feature. Every custom control carries `WidgetInfo`: bar buttons
  (their hint is the name), thumbnails ("‹app› window: ‹title›, showing now"),
  switches (CheckBox, selected state), segmented controls (RadioButton), the
  connect screen's rows/tiles/links, drawer app rows, the Quality combo box,
  Disconnect, and the files chip's progress bar (ProgressIndicator, "42 percent").
  Native egui buttons/text fields (Settings rows, menus, the pairing overlay,
  the tour card, the files chip's buttons) carry their own names; text fields are
  labelled by their visible labels.
- **The picture** is one focusable element named "Mac screen of ‹Mac›. Keys and
  clicks go to the Mac. Tab moves to Sill's controls." plus any cover/reconnecting
  words showing. It takes the keyboard when nothing has it or when clicked, and
  never steals it back; arrows and Escape stay the Mac's while it has focus, Tab
  does not — Tab reaches the bar, drawer, Settings and overlays in layout order.
- **Focus visibility.** Every custom control draws a 2 pt accent ring inside its
  corners while focused (bar buttons, Aa, switches, segmented pills, thumbnails,
  drawer rows, connect rows/tiles, the picture's edge).
- **200% scaling.** egui follows the OS pixels-per-point; the Settings panel and
  Apps drawer clamp to the window instead of running off it, the bar's thumbnails
  scroll, and overlays clamp their width. Checked with `SILL_TEST_SCALE=2`
  (screenshot `screenshots/scale-200.png`): at a logical 720×450 the panel is
  usable and scrolls, Disconnect stays pinned.
- **High contrast.** `theme::high_contrast()` reads Windows'
  `SPI_GETHIGHCONTRAST` (test hook `SILL_TEST_HIGH_CONTRAST=1`). egui's own
  widgets then go black/white/yellow with 2 pt edges. Sill's painted surfaces
  keep the theme tokens, whose text pairs all clear WCAG AA 4.5:1 — measured by
  `theme::tests::text_colours_clear_wcag_aa_on_their_surfaces`, not eyeballed.
  Screenshot: `screenshots/high-contrast.png`.

## Known limits (honest list)

- **No live announcements.** egui/AccessKit here has no announcement channel, so
  status changes (pairing result, transfer done, reconnecting) are readable by
  navigating to them, not spoken unprompted. iOS posts announcements; this client
  cannot yet.
- **High contrast themes** (the four Windows HC themes' own colours) are not
  adopted for the painted surfaces; only egui widgets switch. The tokens are
  dark with AA text, but they are not the user's chosen HC palette.
- **The Mac's own content** inside the picture is a video frame: Narrator sees
  the one named picture element, not the Mac's UI. That is inherent to streaming.

## Still needs real Windows + Narrator

1. Tab order end to end (connect screen → bar → drawer/Settings → overlays →
   picture) and that Space/Enter activate every custom control.
2. Narrator reading of names/roles/states (switches, segmented, progress,
   thumbnails, the picture) and of the pairing/tour/files overlays.
3. A Windows high-contrast theme on: egui widgets, focus rings, and whether the
   painted surfaces need the theme palette after all.
4. 200% display scaling on a real monitor (mixed-DPI moves between monitors).
5. Windows text-size (accessibility) settings beyond display scaling.
