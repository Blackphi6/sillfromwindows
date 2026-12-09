# Upstream sync

Sill for Windows is a fork of [Saffsanity/sill](https://github.com/Saffsanity/sill). `main` is
upstream `main` plus one commit per sync that carries the fork's only additions:

- `WindowsClient/` — the Windows client.
- `docs/windows-client-plan.md`, `docs/windows-client/` — its plan, coverage matrix and wire spec.
- The credit at the top of `README.md` and `NOTICE`.
- `AGENTS.md`, `AGENT.md`, `HANDOFF.md`, `WindowsClient/AGENTS.md` and the mock screenshots in
  `docs/windows-client/screenshots/`.
- A four-line Windows pointer at the top of `CLAUDE.md`.

Upstream code is not edited. Two upstream files carry fork lines — the README credit and the
CLAUDE.md pointer — so keep both at the top when merging; everything else is a normal merge.

## This sync (2026-12-09)

- **Base:** upstream `main` `2870b67` (2026-12-08, Sill 0.7.0), 654 commits past the previous
  base `c33d105` (0.6.3). The merge was clean — no conflicts; the README credit and the
  CLAUDE.md pointer carried over untouched. Backup tag: `backup/pre-0.7.0-sync-2026-12-09`.
- **Carried over:** `WindowsClient/` and the Windows docs, unchanged by the merge itself.
- **Upstream moved from 0.6.3 to 0.7.0**, and added files and photos between the Mac and a
  device (kinds 34/49), the Virtual Desktop (a desktop of the Mac's own, set from a device),
  clipboard images (kind 32 generation 2), Apple Pencil input (kind 45), cursor kinds
  (kind 50), the privacy darken/lock of the Mac's own screen, and a headless-Mac display.
  The Python oracle (`Scripts/sillclient.py`) grew a matching files implementation; its
  `viewport()` moved inside `main()`, so the Rust oracle test now seeds the script's own
  no-flag defaults before executing it.

## What the Windows client does with the new wire

The framing reader maps an unknown kind to `Unknown(n)` and skips it by length, and serde ignores
unknown JSON fields, so the additive changes do not break an older Windows build:

- `nextDisplay` (kind 47): the Windows Desktop button now sends it while the Desktop streams on a
  Mac with two stops or more; the button reads "Desktop 2" and shows a dot per stop.
- `Hello.offConsoleView`: this client does not send it, so the host behaves as it does for any older
  device (the locked list, no windows).
- `Goodbye.restarting`: carries the Mac's `message` and `reconnect: true`; the client's unknown-reason
  path already shows the Mac's words and reconnects (`controller/words.rs`).

These are **wire compatibility**, not feature parity. The Desktop's displays are now ported; Privacy
mode and one-click update are host-side and need no client work. The off-console view remains
Windows work for later; the coverage matrix tracks it.

## What 0.7.0's wire means here (2026-12-09)

- **Files (kinds 34/49):** the full wire — chunk framing, the `FileTransfer` JSON and its
  constructors, the FileFlow windows, the Mac's file-name cleaning and uniquifying, SHA-256
  end checks, and pure sender/receiver engines — is implemented and unit-tested in
  `sill-proto/src/files.rs`. The app does not drive it yet: `Hello.files` stays unset, so a
  0.7.0 Mac neither offers files to this client nor accepts its offers. Wiring it into the
  stream UI is the follow-up feature.
- **Virtual Desktop:** `StreamSettings`/`HostSettingsChange` carry `virtualDesktop` and
  `virtualDesktopApps`; `HostSettingsState` carries `virtualDesktopState`; the window list
  carries `desktopVirtual` (the Desktop stepping reaches it) and `files`. The Settings panel
  shows the two switches when a Mac offers them (paired sessions only), with the Mac's note
  and the size/rate line — ported, mock case `settings-vdesk`.
- **Clipboard images:** the generation-2 shape (`accepts`, `image`, `imageType`) and the
  12 MiB device-side kind-32 cap are in sill-proto; the client stays generation 1 and never
  sends `accepts` or `image`.
- **Kind 45 `pen`** is Apple Pencil only — named, never sent. **Kind 50 `cursorKind`** is
  parsed as a known kind and ignored (this client draws its own cursor).
- **Host-side only, no client work:** the privacy darken/lock and the headless-Mac display;
  0.7.0's recording work is likewise the Mac's alone — no recording message crosses the wire.

## The next sync

```sh
git fetch upstream main
git switch main
git merge upstream/main
# WindowsClient/ is additive; resolve only if upstream touched it (it has not)
cd WindowsClient && cargo test --workspace && cargo fmt --check
cargo clippy -p sill-app -p sill-media --all-targets -- -D warnings
cargo build --release -p sill-app
git commit            # "Sync upstream main <sha>"
git push origin main
```

If GitHub resets the connection on this network (China), use HTTP/1.1 for the fetch:

```sh
git -c http.version=HTTP/1.1 -c http.lowspeedlimit=0 fetch upstream main
```

Keep the `upstream` remote pointed at `https://github.com/Saffsanity/sill.git`:

```sh
git remote add upstream https://github.com/Saffsanity/sill.git   # once
git remote set-url upstream https://github.com/Saffsanity/sill.git
```
