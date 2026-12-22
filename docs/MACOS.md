# macOS

**Status: experimental.** `SearchEverything.dmg` on the [latest release](../../../releases/latest) runs on Apple Silicon and Intel Macs with macOS 12 or newer. It is built from the same source as the Windows version. It is not notarized and is only lightly tested on real Macs. AI search is not available on macOS yet.

Build it yourself: `bash build-macos.sh` (needs the Xcode command line tools and rustup).

First run: the app is not notarized. Right-click > Open the first time.
- Start at login is ON by default (LaunchAgent `~/Library/LaunchAgents/com.saleque.everythingrust.plist`, `--background`). macOS may show a one-time "App Background Activity" notice; manage it in System Settings > General > Login Items & Extensions.
- macOS asks permission once per protected folder (Desktop, Documents, Music, Dropbox/Google Drive folders, removable drives...). Granting **Full Disk Access** (System Settings > Privacy & Security) to Search Everything avoids the prompts and also lets it index Mail, Safari etc.
- Global hotkey: Cmd+Option+Space. Menu-bar icon: Show / Re-scan now / Sync cloud drives now / Exit. Cmd+, opens Options, Cmd+Q quits.
- Data: `~/Library/Application Support/EverythingRust`. Cloud tokens: login Keychain (service `com.saleque.everythingrust`).
- Indexer: `EverythingRust --daemon`, started by the app, own process at background priority; quits with the app.
- Test hooks: `EV_DATA_DIR`, `EV_ROOTS=/a:/b`, `EV_SAVE_SECS`, `EV_NO_STARTUP`.
- Updates: [UPDATES.md](UPDATES.md).
