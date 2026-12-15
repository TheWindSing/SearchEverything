# Search Everything — *powered by Rust*

**A Rust alternative to [Everything](https://www.voidtools.com/): instant file-name search for your PC, with a fast index, a tiny memory footprint, and file search across Google Drive, OneDrive and Dropbox in the same window.**

![Search Everything main window](docs/screenshots/01-search.png)

> Independent open-source project. It is **not affiliated with, endorsed by, or derived from voidtools' Everything**; the name is used only to describe what kind of tool this is.

| | |
|---|---|
| **Platforms** | Windows 10/11 · macOS 12+ (experimental dmg, see below) |
| **Language** | Rust (egui GUI) |
| **Installer size** | about 3.2 MB (the program itself is about 4 MB) |
| **License** | MIT |

## Why

* **Fast.** Searching an index of 3.5 million files takes roughly **15–30 ms** on the author's PC (measured, details below). Results update as you type.
* **Also searches your cloud drives.** Google Drive, OneDrive and Dropbox file names, sizes and dates show up next to the files on your PC, with a small badge telling you where each one lives. Only metadata is read (read-only); nothing is downloaded.
* **Very light on the computer.** The search window uses about **12 MB of private memory** with 3.5 million files loaded, about **7 MB** while hidden in the tray, and the background indexer idles at about **1 MB**. It pauses re-scans while the PC is busy or on low battery.
* **Everything you expect:** live NTFS indexing, search syntax (`ext:`, `size:`, `dm:`, `regex:` …), content search, tabs, filters, details pane, dark mode, adjustable text size, global hotkey, tray icon, start with Windows.

## Screenshots

| Search with highlights and details pane | Dark mode |
|---|---|
| ![](docs/screenshots/01-search.png) | ![](docs/screenshots/02-dark-mode.png) |
| **Filters (audio, documents, cloud drives …)** | **Built-in search syntax help** |
| ![](docs/screenshots/03-filters.png) | ![](docs/screenshots/04-search-syntax.png) |
| **Options** | **About** |
| ![](docs/screenshots/05-options.png) | ![](docs/screenshots/06-about.png) |

*The screenshots use a made-up demo index (no real files).*

## Download and install (Windows)

1. Open the [**Releases** page](../../releases/latest) and download **`SearchEverything-Setup.exe`** (installer) or **`SearchEverything-portable.exe`** (the program alone, no installer).
2. Run the installer. It asks for administrator rights because the live NTFS indexer needs them.
3. Windows SmartScreen may warn that the publisher is unknown, because the installer is **not code-signed yet**. Choose *More info → Run anyway*. You can verify the download against the SHA-256 checksums in the release notes.
4. Search Everything starts hidden in the tray when you sign in to Windows. Press **Ctrl+Alt+Space** to show or hide the window.

Full guide: [docs/INSTALL-WINDOWS.md](docs/INSTALL-WINDOWS.md) · How to search: [docs/USAGE.md](docs/USAGE.md) · Cloud drives: [docs/CLOUD-SETUP.md](docs/CLOUD-SETUP.md)

## macOS (experimental)

A universal **`SearchEverything.dmg`** (Apple Silicon and Intel, macOS 12 or newer) is attached to the [latest release](../../releases/latest), together with the source of the macOS port (`SearchEverything-macos-source.zip`).

1. Open the dmg and drag **Search Everything** to **Applications**.
2. The app is **not notarized** (ad-hoc signed only), so the first launch is blocked: **right-click the app, Open, Open** (or *System Settings, Privacy & Security, Open Anyway*).
3. It starts at login by default (menu-bar icon), global hotkey **Cmd+Option+Space**. Granting *Full Disk Access* avoids per-folder permission prompts.

This build is **experimental**: it was built on a Mac but is only lightly tested, and the speed and memory numbers below were measured on Windows. Please report problems as issues. Details and the port notes: [docs/MACOS.md](docs/MACOS.md) and [macos/MACOS_BUILD_INSTRUCTIONS.md](macos/MACOS_BUILD_INSTRUCTIONS.md).

## Features

* **Instant search** over an index sorted by name; AND / OR / NOT, quoted phrases, wildcards, case, whole word, path and regex modes.
* **Live NTFS index** using the master file table and change journal (background indexer running as administrator), plus timed re-scans for drives without an MFT (USB sticks, FAT, Google Drive for desktop).
* **Cloud drive search** for Google Drive, OneDrive and Dropbox through each service's official API (read-only, metadata only). You create your own free client ID once; see [docs/CLOUD-SETUP.md](docs/CLOUD-SETUP.md).
* **Content search** (`content:`) inside text, code, docx, xlsx and pptx files.
* **Tabs**, filter chips, sortable columns, details pane (hide and show with one click or Alt+P), bookmarks, history.
* **Text size** control (View → Text Size, Options → View, Ctrl+Shift+= / Ctrl+Shift+-), plus window zoom.
* **Light and dark themes.**
* **Light on resources:** the index file is memory-mapped, equal file names are stored once, results are 4 bytes per hit, the window releases the index after being hidden for a while, and background scans pause when the PC is busy.

## Measurements

Measured by the author on one Windows 11 PC with an index of **3,489,195** files (release build, warm cache). These are single-machine numbers, not a benchmark against other programs.

| What | Result |
|---|---|
| Search `thesis` | about 15–18 ms |
| Search `thesis ext:docx` | about 15 ms |
| Everything shown (empty query, 3.5 M rows) | about 18 ms |
| Window open, private memory | about 12 MB (the rest of the working set is shared, reclaimable file cache) |
| Window hidden in tray, private memory | about 7 MB |
| Background indexer, idle / peak while scanning | about 1 MB / about 150 MB |
| Index file on disk | about 110 MB for 3.5 M files |
| `regex:` queries | slow (about 1 s for 3.5 M names); plain queries are the fast path |

## Status and honesty

* Windows: used daily by the author. The cloud sign-in code (OAuth with PKCE and Windows' own HTTPS client) was tested against test endpoints but **not yet against real Google, Microsoft and Dropbox accounts in every setup**; please open an issue if sign-in fails.
* The administrator NTFS (MFT/USN) indexer works on the author's machine; more testing on other machines is welcome.
* macOS: experimental dmg, not notarized, lightly tested.
* One account per cloud service for now. Files of 2 GiB and larger are stored with 1 KiB size precision; dates are exact to the second from 1970 to 2106.

## Build from source

```powershell
git clone https://github.com/amsaleque/SearchEverything.git
cd SearchEverything
cargo build --release          # needs Rust (stable) and the MSVC build tools
# program: target\release\EverythingRust.exe
# installer (optional): Inno Setup 6, then  ISCC installer.iss
```

More in [docs/BUILD.md](docs/BUILD.md). The internal program file name `EverythingRust.exe`, the settings folder `%APPDATA%\EverythingRust` and the scheduled task name are historical and kept so that upgrades keep your settings.

## Project layout

| Crate | Purpose |
|---|---|
| `ev-index` | index data structure, search engine, file format (memory-mapped, little endian) |
| `ev-ntfs` | NTFS MFT reader and USN change journal (Windows, administrator) |
| `ev-cloud` | Google Drive / OneDrive / Dropbox OAuth and metadata sync |
| `ev-app` | the GUI (egui), tray, hotkey, background daemon |
| `ev-cli` | small command-line tool for testing the index |

## License

[MIT](LICENSE) © Dr. Ahmed Mortuza Saleque
