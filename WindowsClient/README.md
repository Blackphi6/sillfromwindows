# Sill for Windows

> A fork of [Sill](https://github.com/Saffsanity/sill), which is the work of
> [Noah Saffer (@Saffsanity)](https://github.com/Saffsanity) and the Sill contributors. Everything
> outside `WindowsClient/` in this repository is theirs; this folder is the Windows client the fork
> adds. Agents and maintainers: read [`../AGENTS.md`](../AGENTS.md) and
> [`../HANDOFF.md`](../HANDOFF.md) first.

A viewer for Sill for Mac on Windows 10 and 11: pair once with the Mac's code, then stream one of its
windows, or the Desktop, and use it with this PC's mouse and keyboard, at home or through
Tailscale or a VPN. Files move both ways (drop them on the picture; received files land in
Downloads › Sill), the clipboard can include images, and Settings has Pair This PC…, Take the
Tour and Check for Updates. The plan, decisions and tickets are in
`../docs/windows-client-plan.md`; accessibility notes are in
`../docs/windows-client/accessibility.md`.

## Use it

1. On the Mac, Sill for Mac 0.6 or later (0.7 for files and clipboard images). Away from home:
   Sill › Settings › Remote Access on.
2. Run the installer (`Sill-windows-x64-setup.exe`, from the
   [release page](https://github.com/Blackphi6/sillfromwindows/releases)) — it installs per-user,
   registers the `sill://` handler, and uninstalls cleanly. It is unsigned for now:
   SmartScreen › More info › Run anyway. A zip of the same files works too.
3. A Mac on the same network is listed; click it. Otherwise **Add a Mac…**, type the Mac's
   address (its Tailscale name or address, shown in Sill › Settings › Remote Access) and the
   12-digit code from Sill › Settings › Devices › Pair iPhone or iPad….

Keys: Ctrl is ⌘ (Ctrl+C, Ctrl+V, Ctrl+Tab…), Alt is ⌥. Ctrl+wheel zooms this PC's picture.
Your settings and this PC's key live in `%APPDATA%\Sill`; files from the Mac land in
Downloads › Sill.

## Updates and support

Settings › This PC › **Check for Updates** asks GitHub for the latest Windows release and
opens its [release page](https://github.com/Blackphi6/sillfromwindows/releases) when one is
newer; Sill never downloads or installs anything by itself. For help, open an issue on that
repository with what the Mac and this PC show; never attach `%APPDATA%\Sill`, pairing codes,
or screenshots of your Mac's screen.

## Build

Workspace crates: `sill-proto` (the wire), `sill-net` (identity, pairing, TLS, the session),
`sill-media` (FFmpeg decode loaded at run time, sound playout), `sill-app` (the app: egui on wgpu).

```
cargo test --workspace                       # on Linux, macOS or Windows
cargo build --release -p sill-app            # on Windows: target/release/Sill.exe
scripts/package-windows.sh                   # from Linux: target/dist/Sill-windows-x64.zip
```
`package-windows.sh` cross-compiles with cargo-zigbuild (`pip install --user ziglang`,
`cargo install cargo-zigbuild`) and adds FFmpeg 8.1.4's LGPL shared DLLs (pinned, checksum
checked) beside `Sill.exe`. On Windows itself, copy `avcodec-62.dll`, `avutil-60.dll`,
`swscale-9.dll` and `swresample-6.dll` from an FFmpeg LGPL shared build next to `Sill.exe`.

## Test hooks (TEST ONLY, inert unless set)

- `SILL_TEST_MOCK=<case>`: labelled sample data, no network (cases in `ui/connect.rs`,
  `ui/stream.rs`).
- `SILL_TEST_SHOT="a.png@2;b.png@5"`, `SILL_TEST_QUIT_AFTER=6`, `SILL_TEST_WINDOW=WxH`:
  screenshots of what the app drew.
- `SILL_TEST_CONNECT=<Mac ID>`: connect to a saved Mac at launch. `SILL_HOME=<dir>`: the
  settings folder. `SILL_TEST_STREAM_OPEN=settings,drawer,menu,aa,files,pairing` opens those
  at start; `SILL_TEST_SCALE=2` draws at 200%; `SILL_TEST_HIGH_CONTRAST=1` forces the
  high-contrast widgets.
- `scripts/run-headless.sh <cmd>`: runs the Linux build under Xvfb with software GL.
- `crates/sill-net/examples/sill_cli.rs`: pair, open a session, `--dump` a capture.
