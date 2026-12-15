# Search Everything for macOS: instructions for Claude (running on a Mac)

You are Claude running on a Mac. Your job: port the Windows app in `source/` to macOS and produce a signed, drag-to-install `SearchEverything.dmg`.
Publisher: Dr. Ahmed Mortuza Saleque. App name: "Search Everything". Bundle id: `com.saleque.everythingrust`.
Read `source/DESIGN.md`-style notes below, then work step by step. Ask the user only for things only they can do (Apple Developer ID, passwords, OAuth client IDs).

## What the app is
Instant file search (voidtools "Everything" clone) in Rust + egui, plus search of Google Drive / OneDrive / Dropbox.
Features to keep: instant substring/wildcard/regex search, `ext: size: dm: path: dir: file: cloud: local: src: content:` syntax,
tabs (restored on restart), filter chips, details pane, match highlighting, light/dark theme, fuzzy fallback, content search,
compare two folders, duplicates finder, bookmarks, export CSV, tray icon with Show / Re-scan / Exit, global hotkey (use Cmd+Option+Space),
start at login, timed + on-demand re-scan with progress and ETA, cloud sync (OAuth + PKCE, tokens in the macOS Keychain).

## Workspace map (`source/` = Cargo workspace)
| crate | portable? | macOS work |
|---|---|---|
| `ev-index` | yes (pure Rust) | none. Paths use `\`: make the separator a `const SEP: char` (`\\` on Windows, `/` on macOS) and fix `path()`, `add_tree`, parent splitting in `ev-app`. |
| `ev-ntfs` | NO (NTFS MFT/USN) | skip on macOS. Replace with the folder walk (`Index::add_tree`) plus live updates via the `notify` crate (FSEvents). |
| `ev-cloud` | mostly | replace Windows DPAPI token storage (`CryptProtectData`) with the macOS Keychain (`security-framework` crate). Loopback OAuth, Google Drive v3, Graph delta and Dropbox code is portable. Replace `rundll32 url.dll` with `open <url>`. |
| `ev-cli` | yes | keep. |
| `ev-app` | partly | see below. |

### `ev-app` Windows-only pieces to replace
- `tray.rs` (raw Win32 tray, hotkey, hide/show window by title): use `tray-icon` + `global-hotkey` crates; hide/show through eframe `ViewportCommand::Visible`. Close button hides the window (keep running in the menu bar). Menu-bar icon should be a template image.
- `icons.rs` (SHGetFileInfoW file icons): use `NSWorkspace.iconForFile` via `objc2-app-kit`, or fall back to a generic folder/file glyph.
- `daemon.rs`: no MFT. Run a background thread (or a LaunchAgent with `--daemon`) that walks `/Users`, `/Applications`, `/Volumes/*` and external drives, watches with `notify`, and re-scans every N minutes (setting `rescan_minutes`). Keep status.json progress/ETA. Skip `/System`, `/private/var`, `/dev`, `.Trash`. Request Full Disk Access guidance in the first-run dialog (needed to index Mail, Safari, etc.).
- `main.rs` single-instance named mutex: use a lock file in `~/Library/Application Support/EverythingRust/`.
- `settings.rs` data dir `%APPDATA%\EverythingRust` becomes `~/Library/Application Support/EverythingRust`.
- Windows fonts (`segoeui.ttf`): use system fonts (SF via `egui` default or load `/System/Library/Fonts/SFNS.ttf`, with `Menlo`/`Apple Symbols` fallbacks). Icon glyphs used: ⟳ ✕ ▲ ▼ ● ✓.
- Start at login: write `~/Library/LaunchAgents/com.saleque.everythingrust.plist` (RunAtLoad, args `--background`) or use `SMAppService`.
- Menu bar: macOS apps use the global menu bar. Keep the in-window egui menu, and also add a native menu with the About / Preferences (Cmd+,) / Quit (Cmd+Q) items if feasible. Map Ctrl shortcuts to Cmd (egui `Modifiers::COMMAND` already does).
- Open / Show in Finder: `open <path>` and `open -R <path>`.
- Content search must skip cloud placeholders (iCloud Drive `.icloud` files, OneDrive/Dropbox/Google Drive File Provider dataless files: check `st_flags & SF_DATALESS`), so nothing gets downloaded.
- Drop the `windows` crate dependency behind `#[cfg(windows)]`; add `#[cfg(target_os = "macos")]` implementations.

## Build steps
1. Install tools: Xcode command line tools, Rust (`rustup`), `cargo install cargo-bundle` (or use `cargo-packager`), `brew install create-dmg`.
2. Make `cargo build --release` pass for both `aarch64-apple-darwin` and `x86_64-apple-darwin`; combine with `lipo -create` into a universal binary.
3. Icon: `icon/AppIcon.iconset` is provided as PNGs (16 to 1024). Run `iconutil -c icns AppIcon.iconset -o AppIcon.icns`.
4. Bundle: `SearchEverything.app/Contents/{MacOS/EverythingRust, Resources/AppIcon.icns, Info.plist}`. Info.plist keys: CFBundleName "Search Everything", CFBundleIdentifier, CFBundleShortVersionString (use the Cargo version), LSMinimumSystemVersion 12.0, NSHighResolutionCapable true, LSUIElement false (set true only if you make it a pure menu-bar app), NSDesktopFolderUsageDescription / NSDocumentsFolderUsageDescription / NSRemovableVolumesUsageDescription.
5. Sign: `codesign --deep --force --options runtime --sign "Developer ID Application: <NAME> (<TEAMID>)" SearchEverything.app`. The user must supply the Developer ID certificate. Without it, build an unsigned dmg and tell the user to right-click > Open the first time.
6. DMG: `create-dmg --volname "Search Everything" --window-size 560 360 --icon-size 100 --icon "SearchEverything.app" 140 170 --app-drop-link 420 170 SearchEverything-<version>.dmg SearchEverything.app`.
7. Notarize (if signed): `xcrun notarytool submit SearchEverything-<version>.dmg --apple-id <id> --team-id <TEAMID> --password <app-specific-password> --wait` then `xcrun stapler staple SearchEverything-<version>.dmg`.
8. Test on a clean user account: first-run welcome dialog, search, tabs, content search, tray menu, hotkey, start at login, re-scan progress, cloud sign-in (loopback redirect works in the default browser).

## Acceptance checklist
- [ ] `ev-index` unit tests pass on macOS (`cargo test -p ev-index`).
- [ ] App starts, indexes the home folder within about a minute, searches as you type in under 50 ms.
- [ ] Close button hides to the menu bar; menu-bar icon menu has Show, Re-scan, Exit.
- [ ] Cmd+Option+Space shows the window with the search box focused.
- [ ] Starts at login hidden (`--background`).
- [ ] Cloud sign-in works for Google Drive, OneDrive, Dropbox after the user adds client IDs (see Options > Cloud drives; redirect URIs are `http://127.0.0.1`/`http://localhost`, Dropbox `http://localhost:53682`).
- [ ] DMG opens, shows the app and an Applications shortcut, and the app launches from /Applications.

## Notes
- Do not copy voidtools code or assets. The app is independent.
- The logo (File Lens: magnifier with a document inside, white on blue #2563EB) is in `icon/`. macOS icons use a rounded-square with about 10% padding; `icon/AppIcon_1024.png` is already prepared.
- Keep the version in sync with `ev-app/Cargo.toml`.

## Product name and resource rules (added after the first Windows release)
- Display name: **Search Everything**, subtitle **powered by Rust** (show it in the About box, the welcome dialog and the dmg background). Internal crate and binary names stay `EverythingRust`; the bundle is `SearchEverything.app`.
- Very low resource use is a hard requirement. The Windows build learned these lessons; keep them on macOS:
  - No second copy of names in memory: names are stored once, lowercase is folded on the fly (non-ASCII names keep a small side table). About 50 bytes per file.
  - The index file is streamed in (no whole-file buffer) and written through a temp file; the file is replaced only if its content changed, so the GUI does not reload needlessly.
  - The GUI does not reload the index while its window is hidden; when hidden to the menu bar, release memory (Windows uses `SetProcessWorkingSetSize(-1,-1)`; on macOS drop caches and let the OS compress, or `madvise(MADV_FREE)` big buffers).
  - Re-scans after the first one wait while the Mac is busy: CPU above a limit (default 50 %), battery saver or battery at or below 20 %, or memory pressure. Check CPU with `host_processor_info`, memory with `vm_statistics64`, power with `IOPSCopyPowerSourcesInfo` and `NSProcessInfo.lowPowerModeEnabled`. An explicit "Re-scan now" always runs. While scanning, use few threads (3) and low priority (`setpriority(PRIO_DARWIN_BG)` or QoS `.utility`/`.background`).
  - Live file watching (FSEvents) replaces periodic full scans where possible; save to disk at most every 5 minutes and only when the PC is calm.
  - Status text shows "Paused: PC is busy (N% CPU)" in amber while waiting.

## More memory savings (v0.4.1): keep these on macOS too
These live in the portable `ev-index` crate, so they come along with the source:
- `Entry` is 20 bytes (was 32): size is exact below 2 GiB and rounded to 1 KiB above, mtime is a `u32`. The on-disk format (EVIDX3) matches, and old formats still load.
- Names are stored once (no lowercase copy); lowercase is folded on the fly; non-ASCII names keep a small side table.
- `name_order()` uses 8-byte prefix keys and a parallel merge sort (about 1 s for 3.5 M files).
- Windows only: the NTFS record map is a dense `Vec<u32>` instead of a HashMap. On macOS there is no such map (FSEvents gives paths), so use a path-hash to id table sized to the entry count, not a `HashMap<String,..>`.
- App behaviour to replicate: when the window is hidden in the menu bar, release memory at once, and after N minutes (default 5) free the whole index; reload it when the window is shown ("Loading index..." in the status bar). Do not reload the index while hidden. Setting name: `free_min` (0 = keep).

## Memory-mapped index (v0.5.0): the biggest saving, and it is portable
- The index file (EVIDX5, little endian) is laid out exactly like the in-memory arrays: 64-byte header, 20-byte entries sorted by lowercase name, name bytes (equal names stored once), small `extra` and `links` tables. The search window memory-maps it (crate `memmap2`) through a private hard link in `<data dir>/cache`, so searching needs no private copy: about 12 MB private memory for 3.5 M files, the rest is OS file cache that the system can drop at any time.
- The indexer writes `local.bin.tmp` and renames it over `local.bin`; the window keeps its mapped hard link, so the swap is safe (verified on Windows; macOS allows this too). The window opens the new file when it is shown again.
- All of this is in `ev-index` (`Index::open`, `Store`, `write_to`) and works unchanged on macOS (Apple Silicon and Intel are both little endian). Keep `Entry` at 20 bytes (`repr(C)`), there is a compile-time assert.
- Also keep: result lists are 4 bytes per hit (2 bits source, 30 bits id); the indexer reserves buffers from the previous scan's header (`peek_counts`) so growing does not double memory; names that are equal share storage while building (`begin_build`/`compact`).

## v0.5.1 notes
- Text size: setting `font_pct` (60-220, default 100) scales every font through `fscale()`/`f()` in `ev-app/src/ui.rs`; View > Text Size, Options > View, Ctrl+Shift+= / - / 0 (use Cmd on macOS, already mapped by `Modifiers::COMMAND`).
- Cloud HTTP: `ev-cloud/src/http.rs` uses WinHTTP on Windows and `ureq` elsewhere (macOS uses the `ureq` branch, so keep that dependency under `[target.'cfg(not(windows))']`). Optionally switch the macOS branch to NSURLSession later to drop the bundled TLS.
- Release profile is size-first (`opt-level = "z"`, fat LTO, strip) except `ev-index` which stays `opt-level = 3`.

## Start at login (macOS) - REQUIRED, same behaviour as Windows
Windows starts the app hidden in the tray at logon (default ON, Options > General "Start with Windows", `--background`). Do the same on macOS:
- Replace the Windows-only `set_startup(on)` in `ev-app/src/ui.rs` with a `#[cfg(target_os = "macos")]` version that writes or deletes `~/Library/LaunchAgents/com.saleque.everythingrust.plist`:
  `Label` = com.saleque.everythingrust, `ProgramArguments` = [path to the app's executable inside the .app bundle (`Contents/MacOS/EverythingRust`), `--background`], `RunAtLoad` = true, `ProcessType` = Interactive, `LimitLoadToSessionType` = Aqua.
  Enable with `launchctl bootstrap gui/$(id -u) <plist>`, disable with `launchctl bootout gui/$(id -u) <plist>` and delete the file. (`SMAppService.mainApp.register()` is the modern alternative if you add objc bindings.)
- Keep the default ON and the same Options checkbox text ("Start with the computer"). `--background` must start with the window hidden and only the menu-bar icon, and the daemon must start with the app (same low-resource rules).
- The installer/DMG first run may ask the user once to allow the login item in System Settings > General > Login Items; mention that in the README.
