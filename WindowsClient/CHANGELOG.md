# Changelog: Sill for Windows

## Unreleased
- Settings keyboard scrolling (2026-12-11): the Settings list now scrolls with
  PageUp/PageDown/Home/End while the panel is open. Those keys used to go to the Mac
  like every other key, so the panel's lower half was unreachable without a wheel;
  input.rs now keeps them for the panel while it is open (a key already held on the
  Mac still releases). Diagnosis, from the real app under Xvfb with synthetic X11
  events: ordinary wheel events scroll the panel fine, so the "panel does not
  scroll" seen in the UTM VM was that VM channel's synthetic input never reaching
  the guest, plus this keyboard gap. An End key built on f32::MAX panicked inside
  egui (NaN desired size); End now targets last frame's measured maximum offset.
  Verified in the mock: wheel, PageDown, End and Home all land where they should.
- Files verdict (2026-12-11, source-checked): Sill for Mac 0.7.0 advertises files
  v1 (takes) only. `filesGives` in StreamCoordinator.swift is on only when a test
  host picked a file (`filesTestPick`), so a shipping host never offers gives and
  Get Files correctly stays hidden. Not a client negotiation bug; there is nothing
  to fix until a host offers files=2.
- Live pairing test on Windows 11 ARM (UTM, x64 emulation) against Sill for Mac 0.7.0
  (2026-12-10): installer, discovery, pairing, Desktop stream and the Tour all worked.
  Two defects found and fixed: a Mac named in Japanese drew as tofu boxes (no CJK
  fallback face after Segoe UI — Yu Gothic/Meiryo/MS Gothic, YaHei and Malgun are now
  read at run time as fallbacks), and a discovered Mac's pairing card asked for its
  address again (the ask's host now fills the Address field, and the Code field takes
  focus). Disconnecting after that pairing also landed back on the Add a Mac card with
  the spent code still filled in; an ask-opened card now closes itself once pairing is
  idle again.
- Update check (W-43, D3): Settings › This PC › Check for Updates asks GitHub for the
  Windows fork's latest release, compares versions (not strings), and offers Open
  Release Page when one is newer. It never downloads or installs anything; offline or
  no-release-yet reads as "couldn't check" with the release page named.
- README (W-44): installer-first install words, files/clipboard-images/tour mentions,
  Updates and support section, FFmpeg pin corrected to 8.1.4, test hooks listed.
- Accessibility pass (W-28): the picture no longer traps Tab or steals the keyboard
  back (Tab reaches the bar and overlays; arrows/Escape stay the Mac's), every custom
  control draws a 2 pt focus ring, the picture and the files progress bar carry
  AccessKit names, Settings/drawer clamp at 200% scaling (`SILL_TEST_SCALE` hook),
  Windows high contrast (`SPI_GETHIGHCONTRAST`) switches egui's widgets to
  black/white/yellow, and the palette's text pairs are test-measured at WCAG AA.
  What still needs Narrator on real Windows is listed in
  `docs/windows-client/accessibility.md`.
- Take the Tour (W-36): four short cards in TourPolicy version 3's shape (one idea a
  card, at most four rows), worded for a mouse and keyboard — click, right-click,
  drag, wheel, Ctrl+wheel zoom; windows and Desktop; files, clipboard and keys;
  Settings. Rows for what the Mac does not offer are left out. It runs once on the
  first stream (`tourVersion` in prefs.json), replays from Settings › This PC ›
  Take the Tour, and pauses input to the Mac while it is up. Ctrl+wheel now zooms
  this PC's picture (1–4×, about the pointer) without sending the wheel to the Mac.
  Mock case `stream-tour`.
- Pair This PC… over the stream (W-37, kind 21): a Settings › This PC row opens a dim
  overlay, asks the connected Mac to show its code, and takes the typed 12-digit code
  (grouped, Damm-checked as on the connect screen), pairing at the session's own Mac
  pinned to the key the session saw. The stream goes on underneath and input pauses
  while the overlay is up; an away session says pairing works at home instead of
  pretending a code is showing (the remote door ignores kind 21). Mock case
  `stream-pairing`. Not yet tried against a live Mac.
- Files (0.7.0 kinds 34/49) are driven in the app: the hello says `files: 1`; drop files
  onto the picture to send them to the Mac (with the drop point), a Files bar button offers
  Get Files (the Mac's Open panel, `pick`) and Cancel, and a chip over the picture shows
  progress, refusals and the incoming-files question. Received files are written as `.part`
  under Downloads › Sill and renamed only after their SHA-256 checks out; Ask Before
  Receiving Files (on by default) is in Settings › This PC. Sending reads parts from disk
  and receiving drains to disk, so no file is held whole. Needs a paired session and a Mac
  whose window list says `files`; not yet tried against a live 0.7.0 Mac.
- Clipboard images (generation 2): Include Images in Settings › This PC (off by default,
  shown when the Mac's list says `clipboard` 2). On, the subscription says `accepts: 2`, a
  PNG/JPEG from the Mac is written to this PC's clipboard, and a new image here goes to the
  Mac as PNG (8 MiB cap, echo-suppressed by pixel hash). Off, text alone as before.
- Connect screen parity (C03–C08): the list/tiles switch beside the title and in a saved
  Mac's menu (choice stored as `connectionStyle` in `prefs.json`, tiles default); group
  sections ("Other" for ungrouped) with a New Group dialog (Add disabled for a blank name
  or "Other"); tiles with each saved Mac's stored last-frame picture
  (`previews/<macID>.jpg`, at most 640 px wide, a black decode never replaces a good
  picture) or the desktop icon; the row/tile right-click menu (Connect, Connect Remotely,
  Group submenu, Show as List/Tiles, Remove Preview Picture, Forget). Pure rules ported
  from iOS `ConnectionList.swift` into `connection_list.rs` with tests mirroring
  `Tests/checks/connection-list`. Deviation: the preview is the last decoded frame at the
  session's end, not a fresh keyframe asked for on Disconnect.
- Packaging: the pinned FFmpeg autobuild (n8.1.3, 2026-11-08) was pruned by BtbN and 404s;
  re-pinned to autobuild-2026-12-08-12-40, n8.1.4, same DLL names, new SHA256. The package
  script now notes that the pin needs refreshing when BtbN prunes it again.
- Repository: synced to upstream Sill `main` `2870b67` (2026-12-08, Sill 0.7.0); backup tag
  `backup/pre-0.7.0-sync-2026-12-09`. See `docs/windows-client/upstream-sync.md`.
- Settings: the Virtual Desktop switches (0.7.0) — "Virtual Desktop" and "Open Apps on the
  Virtual Desktop" appear when the Mac's settings carry them, on a paired session, with the
  Mac's note and the desktop's size and rate under them.
- Protocol: the 0.7.0 file wire is in sill-proto — kinds 34 (`fileChunk`) and 49
  (`fileTransfer`), the FileFlow windows, the Mac's file-name cleaning, SHA-256 checks, and the
  pure sender/receiver engines, all unit-tested including a full round trip. The app does not
  drive it yet: the hello sends no `files`, so no Mac offers or accepts files from this client.
- Protocol: clipboard generation 2 types and the 12 MiB kind-32 cap are in sill-proto; this
  client stays generation 1 (no `accepts`, never sends `image`). Kinds 45 (`pen`, never sent)
  and 50 (`cursorKind`, ignored) are named so their numbers are not reused.
- Input: a mouse-wheel notch now eases out over a few frames inside a scroll gesture (began, deltas,
  ended) instead of one jump, as jericho0521's Windows client does (Saffsanity/sill PR #207,
  WheelGlide.cs; idea and constants credited in `input.rs`). Not yet tried against a live Mac.
- Repository: synced to upstream Sill `main` `c33d105` (2026-11-20, Sill 0.6.3). See
  `docs/windows-client/upstream-sync.md`.
- UI: the stream screen follows the iPad's metrics and look — an 86 pt (78 compact) bar with 66 pt
  icon-and-label buttons, 104×66 window thumbnails with app badges and the active halo, Segoe UI,
  and a 360 pt Settings panel on the original's 12 pt group cards, switches, segmented controls,
  footnotes and pinned Disconnect.
- Desktop: the Desktop button reads "Desktop N" with a dot per stop and steps through the Mac's
  displays (kind 47) when the Desktop streams; the window list's `desktopDisplays`,
  `desktopDisplay` and `desktopDisplayNames` are read.
- Stream: the Mac's picture is no longer drawn too dark. The video texture is gamma-space, as
  egui-wgpu samples every texture (an sRGB view decoded it a second time: the bar looked right, the
  picture was dim).
- Workspace: sill-proto (wire) and sill-net (identity, pairing, TLS). Plan: docs/windows-client-plan.md.
- sill-proto: framing, kinds 0–28/32/43/44, every payload; 53 tests incl. cross-checks against Scripts/sillclient.py (W-11, W-12).
- sill-net: Damm code, device identity and SPKI fingerprint, Mac ID, pairing proofs, recognition tag, PairLink, kind 18 verification; 62 tests, crypto byte-equal to sillclient.py (W-13, W-15 pure parts).
- sill-net: TLS 1.3 client with the pinned verifier; live handshake with Sill for Mac over Tailscale completed (W-14).
