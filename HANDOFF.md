# Handoff: Sill for Windows

Last updated: 2026-12-09. This file is the current state for whoever picks the work up next; the
durable rules are in [`AGENTS.md`](AGENTS.md), and the plan is
[`docs/windows-client-plan.md`](docs/windows-client-plan.md).

## The repository in one paragraph

This is a GitHub fork of [Saffsanity/sill](https://github.com/Saffsanity/sill), the Mac/iOS app that
streams a Mac window or desktop to an iPhone or iPad. The upstream Mac app, iOS app, wire protocol,
design and documentation are Noah Saffer's work (99% of the repository). The fork adds the Windows
viewer in [`WindowsClient/`](WindowsClient/), a Rust workspace using eframe/egui on wgpu, FFmpeg
(at run time) and Windows DPAPI for the device key. `main` is upstream `main` plus the Windows
folders and the credit/agent docs, so syncing upstream is a normal merge.

- Fork: https://github.com/yravg/sillfromwindows
- Upstream: https://github.com/Saffsanity/sill
- Upstream base at the last sync: `2870b67` (2026-12-08, Sill 0.7.0)
- Working fork for the 0.7.0 sync and the Windows CI: https://github.com/Blackphi6/sillfromwindows
  (branch `sync-0.7.0` off `windows-ci-verify`; the `windows-client` workflow runs there)
- Last feature commit at the time of writing: `bc1bd5e` (the commit that adds this file comes after)
- Branch: `main`; `upstream` remote is set to the GitHub URL.

## Run it now (on the author's PC)

The release build is already made:

```powershell
E:\dev\SillFromWindows\WindowsClient\target\release\Sill.exe
```

The four FFmpeg DLLs are beside it in `target\release`. If an older window is still open, it may be
`Sill.prev.exe` (renamed so a rebuild could link); close it and launch the new `Sill.exe`. The app
stores its paired Mac, key and log in `%APPDATA%\Sill`; never commit that folder. A paired Mac is
configured on this PC, and `SILL_TEST_CONNECT=<Mac ID>` can connect at launch; the ID lives in
`%APPDATA%\Sill\macs.json` (do not copy it into the repo).

To build and check on any Windows machine:

```powershell
cd E:\dev\SillFromWindows\WindowsClient
cargo test --workspace
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo build --release -p sill-app
```

## What works and was verified

- **Pairing and streaming** to Sill for Mac over the home/remote doors, TLS pinning, the window
  list, thumbnails/icons, mouse and keyboard input, menus, clipboard, Settings through the ledger,
  the Apps drawer, thumbnails' right-click window actions, sound wiring, and reconnects.
- **Picture:** the Mac's frame is decoded by FFmpeg and drawn at its own gamma. A live session on
  2026-11-21 showed the Mac picture and the Sill bar at matching brightness (the old
  `Bgra8UnormSrgb` texture had darkened the whole picture a second time).
- **Stream bar:** iPad metrics and look — 86 pt (78 compact) height, 66 pt icon-and-label buttons,
  104×66 thumbnails with app badges, active halo, Segoe UI, vector icons, menu rows, one-thing-open
  behaviour. See `docs/windows-client/screenshots/stream-bar.png` (mock data only).
- **Settings panel:** 360 pt floating panel with the original's header, 12 pt group cards, 44 pt
  rows, real switches, segmented Resolution/Frame Rate, Quality menu, footnotes, orange callouts,
  pinned Disconnect and version line. See `docs/windows-client/screenshots/settings.png` and
  `settings-away.png`.
- **Desktop displays (upstream 0.6.3):** the button reads "Desktop N", shows a dot per stop and
  sends kind 47 `nextDisplay` while the Desktop streams. It reads `desktopDisplays`,
  `desktopDisplay` and `desktopDisplayNames`; older hosts leave them out and behave as before.
  The Mac used for live tests has one display, so multi-display stepping is verified by the pure
  tests and the mock, not on real hardware yet.
- **Upstream compatibility:** unknown kinds are skipped, unknown JSON fields ignored; a
  `Goodbye.restarting` (one-click update) already shows the Mac's message and reconnects through the
  unknown-reason path. `Hello.offConsoleView` is not sent, so the host treats this client as an
  older device (locked list without windows).
- **Checks:** `cargo fmt --check` and `cargo clippy --workspace --all-targets -- -D warnings` are
  clean, and `cargo build --release -p sill-app` succeeds. `cargo test --workspace` is 312 tests:
  311 pass in the Linux VM; the one failure is the mDNS live-browse test, which needs multicast
  membership the VM sandbox refuses (proven with a raw-socket probe) — the same suite passes
  296/296 on the Windows runner at the 0.7.0 sync (GitHub Actions run 48272699268 on
  Blackphi6/sillfromwindows, branch `sync-0.7.0`, fmt/clippy/release build green too); the
  connect-screen-parity branch now passes **312/312 on the Windows runner** too
  (GitHub Actions run 48288408004, 2026-12-09 — the VM's mDNS sandbox failure does
  not occur on the real runner; installer artifact `Sill-windows-x64-setup`). The live check connected to the author's Mac Mini, streamed the
  Desktop, and showed the new bar and Settings.

## Just landed

- **Verification follow-ups, 2026-12-11** (branch `remaining-units`): the Settings
  "does not scroll" report is diagnosed. The real app under Xvfb with synthetic X11
  wheel events scrolls the panel correctly, so the app takes ordinary wheel input;
  in the UTM VM the synthetic channel's button/wheel/key events never reach the
  guest at all (pointer marker lands, nothing responds — UTM toolbar AX clicks
  work, guest input does not). One real app defect was found and fixed: with the
  Settings panel open, PageUp/PageDown/Home/End were forwarded to the Mac, so the
  panel could not be keyboard-scrolled at all. input.rs now keeps those keys for
  the panel while it is open and settings.rs scrolls with them (End targets the
  measured max offset — an f32::MAX sentinel panicked egui with a NaN size).
  Verified in the mock (wheel/PageDown/End/Home) and by a new input unit test.
  Files: source-checked, not a bug — a shipping 0.7.0 host advertises files v1
  (takes) only; `filesGives` needs a test-host pick, so Get Files correctly stays
  hidden. Still blocked on guest input in the VM (needs a working input path or
  the user at the keyboard): live file send drag, clipboard both ways, Pair This
  PC / Tour replay / update-check clicks, multi-display, Narrator sign-off,
  SmartScreen via an in-guest Edge download.
- **Remaining units, all five, Windows CI green 2026-12-10** (branch `remaining-units`,
  pushed to Blackphi6/sillfromwindows only): file transfer + clipboard images
  (`e2bbde3b`), Pair This PC kind 21 (`dfccadf6`), Take the Tour + Ctrl+wheel zoom
  (`3e620b1f`), accessibility code pass (`04f1cf97`), update check + README words
  (`de669520`). Windows CI run 48532261077
  (https://github.com/Blackphi6/sillfromwindows/actions/runs/48532261077) all green:
  check 17m31s (**322 tests passed / 0 failed**), package 8m8s (installer verified).
  Live-Mac verification done 2026-12-10 night in a UTM Windows 11 ARM VM against
  the host MacBook Pro (details/screenshots in the operator's PLAN.md): mDNS discovery
  across UTM shared NAT, pairing, Desktop + window stream, keyboard/mouse input,
  Tour, disconnect/reconnect verified. Three live defects fixed on this branch:
  CJK tofu in Mac names (runtime Windows font fallback), pairing-card address
  prefill, stale pairing card after disconnect (`9a474afa`, `2e72a4a4`); fixed build
  reinstalled in the guest and re-verified (の renders, pairing survived).
  Not live-verified: file send/receive (host advertises files v1; synthetic drag
  did not take), clipboard, Pair This PC / Tour replay / update-check clicks
  (Settings panel did not scroll under synthetic input), Narrator sign-off,
  multi-display hardware.


0. **Connect screen parity (2026-12-09, branch `connect-screen-parity`, commits `a5e6d4e7` + `cbb0dff8`).**
   Tiles/list switch (persisted), group sections + New Group dialog, last-frame preview
   per saved Mac, full row/tile context menu. VM checks green (fmt, clippy, 311/312
   tests); mock screenshots `docs/windows-client/screenshots/connect-tiles.png` and
   `connect-groups.png`. Pushed to Blackphi6/sillfromwindows 2026-12-09 20:08 JST;
   Windows CI **all green** — GitHub Actions run 48288408004
   (https://github.com/Blackphi6/sillfromwindows/actions/runs/48288408004), check
   19m17s / package 7m34s, **312/312 tests**, installer artifact
   `Sill-windows-x64-setup`. See PLAN.md Unit D and matrix C03–C08.
1. **The 0.7.0 sync (2026-12-09, branch `sync-0.7.0`).** Upstream `main` `2870b67` merged clean
   (backup tag `backup/pre-0.7.0-sync-2026-12-09`). The 0.7.0 wire is in sill-proto: the file
   kinds 34/49 with the FileFlow windows, the Mac's name cleaning, SHA-256 checks and pure
   sender/receiver engines (`files.rs`, unit-tested round trip); the Virtual Desktop settings
   fields and state; clipboard generation-2 types and the 12 MiB cap (this client stays
   generation 1); kinds 45/50 named. The Settings panel shows the Virtual Desktop switches
   (mock case `settings-vdesk`). The app now drives files (see Next work 0).
   See `docs/windows-client/upstream-sync.md` and protocol-spec section 11.
2. The dark-picture fix: the video texture is `Bgra8Unorm` (egui's shader does the sRGB work);
   `Bgra8UnormSrgb` decoded it twice.
3. The repository synced to upstream `main` `c33d105` (Sill 0.6.3), with the old history preserved
   by tag `backup/pre-upstream-sync-2026-11-21`. The README and `NOTICE` credit Noah/upstream; the
   GitHub description says the fork and the original.
4. The UI parity pass (bar, thumbnails, Settings, Apps drawer, Segoe UI, vector icons).
5. Desktop displays (kind 47) and the window-list fields.
6. The version line in Settings.
7. Wheel glide, ported from upstream PR #207 (see `WindowsClient/CHANGELOG.md`); not yet tried live.
   Not ported: #207's window-placement memory (a candidate) and its C#/Media Foundation stack; #168 (Java/Swing, never run on Windows) has nothing to take.
8. The handoff pack: `AGENTS.md`, this file, `AGENT.md`, `WindowsClient/AGENTS.md` and mock
   screenshots under `docs/windows-client/screenshots/`.

## Next work, in priority order

0. **Drive the file wire (0.7.0) — done in code 2026-12-10** (branch `remaining-units`):
   `Hello.files: 1`, drag-and-drop send with drop point, Files bar button + Get Files
   (`pick`), progress/refusal chip, Ask Before Receiving Files, received files saved to
   Downloads › Sill after SHA-256; clipboard generation 2 behind Include Images (off by
   default). Mock case `stream-files`. Still needs a live 0.7.0 Mac to verify against.
1. **Connect screen parity — done 2026-12-09, push + Windows CI green.**
   The iPad's connect screen is now ported: tiles/list switch (persisted as
   `connectionStyle` in `prefs.json`, tiles default), group sections and naming
   (`groups.json`, New Group dialog), the last-frame preview per saved Mac
   (`previews/<macID>.jpg`, ≤640 px, a black decode never replaces a good picture),
   the row/tile context menu (Connect, Connect Remotely, Group submenu, Show as
   List/Tiles, Remove Preview Picture, Forget), and the paired-state words (kept
   as they were). Pure rules in `WindowsClient/crates/sill-app/src/connection_list.rs`
   (mirroring `Tests/checks/connection-list`) and the picture in `src/preview.rs`;
   mock cases `connect-tiles` / `connect-groups` with screenshots in
   `docs/windows-client/screenshots/`. Branch `connect-screen-parity`, commits
   `a5e6d4e7` + `cbb0dff8`; VM checks green (fmt, clippy `-D warnings`, tests 311/312 — only the
   known mDNS sandbox failure). Deviations: the preview is the last decoded frame
   at the session's end, not a fresh keyframe asked for on Disconnect; the Group
   menu is a submenu. **Pushed and Windows CI green 2026-12-09** — GitHub Actions
   run 48288408004, 312/312 tests, installer artifact `Sill-windows-x64-setup`.
   What remains for this unit is a live pairing/stream check on real hardware
   (see the outstanding list in PLAN.md). Matrix rows C03–C08.
2. **Pair This PC… over the stream — done in code 2026-12-10** (branch `remaining-units`):
   Settings row, kind 21 ask, dim overlay with the typed 12-digit code, pairing pinned to
   the session's key, input paused, away sessions told pairing is at-home. Mock case
   `stream-pairing`; live Mac check outstanding.
3. **Take the Tour — done 2026-12-10** (branch `remaining-units`): four Windows cards
   (click/right-click/drag/wheel/Ctrl+wheel zoom; windows; files/clipboard/keys;
   Settings) in `tour.rs`, first-run once, Settings row replays it, input paused.
   Ctrl+wheel picture zoom (1–4×) came with it. Mock case `stream-tour`.
4. **Off-console view** (upstream `Hello.offConsoleView`, `LockedMac.viewLine`, PR #316/#340). This
   is privacy-sensitive: it shows the session's desktop while another user is on the Mac. Only add
   it if Enrico explicitly wants it, with a clear opt-in.
5. **Accessibility — code pass done 2026-12-10** (branch `remaining-units`, plan W-28):
   no Tab trap on the picture, focus rings on every custom control, AccessKit names
   incl. picture and progress, 200% clamping, Windows high-contrast detection for
   egui widgets, WCAG AA contrast measured in tests. Narrator sign-off on real
   Windows is still owed — the checklist is `docs/windows-client/accessibility.md`.
6. **Ship.** The Inno Setup script (`WindowsClient/Sill.iss`) and the package script exist and
   register the `sill://` handler per-user; the full install → launch → uninstall cycle is
   verified on the Windows CI runner (Blackphi6 fork, run 48278738858, setup exe uploaded as
   a run artifact). The exe is unsigned (no certificate yet), so SmartScreen warns.
7. **Maintenance.** Sync upstream when Sill for Mac moves (see
   `docs/windows-client/upstream-sync.md`); a monthly check is enough. A Windows CI workflow
   (fmt, clippy, tests, release build) runs on the Blackphi6 fork
   (`.github/workflows/windows-client.yml`); upstream it if the Actions bill allows.
8. **Update check + README words — done 2026-12-10** (branch `remaining-units`, W-43/W-44):
   Check for Updates in Settings against the fork's GitHub releases (D3), README
   installer/support/update words.
9. **Quality, if asked.** The live Mac is classified as *away* (Tailscale) and runs Low · 4 Mbps;
   the host says the link cannot carry a steady picture even at Low. The client now shows that
   callout; raising the away preset is a host/link decision, not a client default. Do not silently
   raise it.

## Where to look

| Need | File |
|---|---|
| The rules for any agent/harness | `AGENTS.md` |
| The plan, PRD, tickets, decisions | `docs/windows-client-plan.md` |
| Screen-by-screen iOS → Windows map | `docs/windows-client/coverage-matrix.md` |
| The wire, kinds and payloads | `docs/windows-client/protocol-spec.md` |
| Upstream sync and the new wire | `docs/windows-client/upstream-sync.md` |
| Client architecture | `WindowsClient/README.md`, `WindowsClient/crates/*` |
| Shared UI look | `WindowsClient/crates/sill-app/src/theme.rs`, `src/ui/widgets.rs` |
| Stream screen and bar | `WindowsClient/crates/sill-app/src/ui/stream.rs` |
| Settings panel | `WindowsClient/crates/sill-app/src/ui/settings.rs` |
| Connect/pairing screen | `WindowsClient/crates/sill-app/src/ui/connect.rs` |
| Controller/session/input | `WindowsClient/crates/sill-app/src/controller.rs`, `src/input.rs` |
| Wire types | `WindowsClient/crates/sill-proto/src/*.rs` |
| Mock cases and screenshots | `WindowsClient/crates/sill-app/src/ui/mock.rs`, `docs/windows-client/screenshots/` |

## Verification recipes

Mock screenshots (no Mac, no network; safe to run while another Sill is open if you use the
`target-diag` build):

```powershell
cd WindowsClient
$env:SILL_HOME='E:\orca\tmp\sill-home'
$env:SILL_TEST_MOCK='stream-desktop'
$env:SILL_TEST_WINDOW='1600x1000'
$env:SILL_TEST_STREAM_OPEN='settings'      # or drawer, menu, aa
$env:SILL_TEST_SHOT='E:\orca\tmp\check.png@2'
$env:SILL_TEST_QUIT_AFTER='3.5'
cargo build --release -p sill-app --target-dir target-diag
.\target-diag\release\Sill.exe
```

A normal `cargo build --release -p sill-app` fails with "Access is denied" while
`target\release\Sill.exe` is running. Close the app, or rename the running exe (the previous session
used `Sill.prev.exe`), or build into `target-diag`. Never delete a running exe by force.

For a live check, launch with `SILL_TEST_CONNECT=<Mac ID>` and a screenshot hook. It connects to the
saved Mac and uses the real identity; do not send input, and do not commit the log, screenshots or
`%APPDATA%\Sill`.

## Traps and risks

- **Upstream edits.** Keep Windows work additive. The only upstream files with fork edits are the
  four-line pointer at the top of `CLAUDE.md` and the credit block at the top of `README.md`;
  `NOTICE` and the agent docs are new files. Keep them while merging.
- **GitHub network (China).** Git over HTTPS can be reset. Fetch/push with
  `git -c http.version=HTTP/1.1 -c http.lowspeedlimit=0 -c http.lowspeedtime=300 …`; this worked.
- **FFmpeg.** The app loads the shared libraries at run time; tests that decode need them (or the
  synthetic fixture). Keep the four DLLs beside the exe; never commit them. The package script pins
  the LGPL build.
- **Python oracle tests.** They use `python3` or `python`; Windows usually has `python`. The tests
  fail rather than skip if neither is present.
- **DPI.** Screenshots are egui's own, in physical pixels; 1600×1000 logical at 150% is 2400×1500.
  Compare mock and live renders at the same scaling.
- **Multi-display.** The Desktop stepping is tested in Rust and the mock; the live Mac has one
  display. Test on a Mac with two screens before calling it done.
- **Security.** `identity.key` is DPAPI-wrapped; `macs.json` contains fingerprints and recognition
  keys. Never commit `%APPDATA%\Sill`, pairing codes, real screen captures or logs. Test hooks are
  inert unless their environment variable is set; keep it that way.
- **Unsigned build.** There is no certificate or installer; SmartScreen warns. Do not claim a
  signed release.

## New-agent checklist

1. Read `AGENTS.md`, this file, and `docs/windows-client-plan.md`.
2. `git pull`; make sure `main` is clean and up to date; check `git log -3` and `git status`.
3. Run `cargo test --workspace`, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D
   warnings` before changing anything.
4. Pick one task from "Next work"; read its iOS source and the coverage row first.
5. Make the smallest complete change; use `theme.rs` and `ui/widgets.rs`; add a pure test or a
   screenshot check.
6. Update `WindowsClient/CHANGELOG.md`, the plan/coverage and this handoff.
7. Run the full checks and a mock screenshot; live-test if a Mac is available.
8. Commit with the house prose style, push `main`, and keep `WindowsClient/` additive.
