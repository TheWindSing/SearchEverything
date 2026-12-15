# macOS

**Status: experimental.** A universal, ad-hoc signed (not notarized) `SearchEverything.dmg` is attached to the [latest release](../../../releases/latest). It was built on a Mac following the plan below and is only lightly tested. The index, search engine and file format (`ev-index`), the cloud sync (`ev-cloud`) and most of the GUI are portable Rust; what still has to be ported and tested on a real Mac is listed below. If you have a Mac and Rust, you are very welcome to help.

## What changes on macOS

| Windows | macOS replacement |
|---|---|
| NTFS MFT + USN journal (`ev-ntfs`) | a normal directory walk (already used for non-NTFS drives); optionally FSEvents for live changes |
| Tray icon | menu-bar icon |
| Start with Windows (registry) | a login item / LaunchAgent that runs `SearchEverything --background` (default on) |
| Global hotkey Ctrl+Alt+Space | a global shortcut such as Ctrl+Option+Space |
| WinHTTP + DPAPI token encryption | `ureq` (already the non-Windows code path) and the macOS Keychain |
| Inno Setup installer | a signed `.app` inside a `.dmg` |
| `%APPDATA%\EverythingRust` | `~/Library/Application Support/EverythingRust` |

The memory-mapped index, shared file names, packed result lists and the "pause when the Mac is busy" logic carry over unchanged.

## Build plan

The step-by-step instructions (written so that a developer or an AI assistant on a Mac can follow them end to end: port, build a universal binary, create the `.app` bundle and the `.dmg`, sign and notarize) are in [`macos/MACOS_BUILD_INSTRUCTIONS.md`](../macos/MACOS_BUILD_INSTRUCTIONS.md).

Quick start for contributors:

```bash
git clone https://github.com/amsaleque/SearchEverything.git
cd SearchEverything
cargo test --release -p ev-index       # the index engine already builds and tests on macOS
```

Please open an issue or pull request if you start on the port, so work is not duplicated.
