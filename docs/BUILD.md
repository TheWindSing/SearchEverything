# Build from source

## Windows

Requirements: Windows 10/11 x64, [Rust](https://rustup.rs) (stable, MSVC toolchain) with the Visual Studio *Build Tools* (C++), and optionally [Inno Setup 6](https://jrsoftware.org/isinfo.php) for the installer.

```powershell
git clone https://github.com/amsaleque/SearchEverything.git
cd SearchEverything
cargo build --release
```

Output: `target\release\EverythingRust.exe` (the program, about 4 MB). The release profile is size-first (`opt-level = "z"`, fat LTO, stripped) except the `ev-index` crate, which stays at `opt-level = 3` because it contains the hot search loops.

Run modes of the same exe:

| Command | Meaning |
|---|---|
| `EverythingRust.exe` | open the window (activates the running copy if there is one) |
| `EverythingRust.exe --background` | start hidden in the tray |
| `EverythingRust.exe --daemon` | background indexer only (run as administrator for the NTFS index) |
| `EverythingRust.exe --new` | open a second window with its own state (for testing) |

Installer:

```powershell
& "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" -Q installer.iss   # writes dist\SearchEverything-Setup.exe
```

Tests and benchmarks:

```powershell
cargo test --release -p ev-index
cargo run --release -p ev-index --example bench -- "$env:APPDATA\EverythingRust\mounted.bin"
```

To test without touching your real index, set `APPDATA` to an empty folder first (`$env:APPDATA = "D:\scratch"`) and run the daemon once; `cargo run --release -p ev-index --example demo -- out.bin` builds a made-up index (this is how the screenshots were made).

## macOS

```bash
rustup target add aarch64-apple-darwin x86_64-apple-darwin
bash build-macos.sh        # dist/SearchEverything.app and dist/SearchEverything.dmg, both for Apple Silicon and Intel
```

## Releases

Pushing a version tag builds and publishes both systems: [UPDATES.md](UPDATES.md).

## Crates

| Crate | Notes |
|---|---|
| `ev-index` | no Windows dependencies; builds anywhere. File format `EVIDX5` (little endian, memory-mappable). |
| `ev-ntfs` | Windows only (DeviceIoControl, MFT, USN journal). |
| `ev-cloud` | OAuth 2.0 + PKCE on a loopback port; HTTPS through WinHTTP on Windows and `ureq` elsewhere. |
| `ev-ai` | optional AI search, Windows only. |
| `ev-app` | egui/eframe GUI and the daemon. Windows-specific parts: tray, hotkey, registry start-up, process priority. |
| `ev-cli` | tiny CLI around the index (`ev mft C D` needs administrator). |
