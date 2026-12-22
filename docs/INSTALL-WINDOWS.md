# Install on Windows

Search Everything runs on Windows 10 and 11 (64-bit).

## Option A: installer (recommended)

1. Download **`SearchEverything-Setup.exe`** from the [latest release](../../../releases/latest).
2. *(Optional)* Check the file against the SHA-256 value in the release notes:
   ```powershell
   Get-FileHash .\SearchEverything-Setup.exe -Algorithm SHA256
   ```
3. Double-click it. Windows asks for administrator permission. This is needed once, to set up the background indexer that reads the NTFS file table.
4. **SmartScreen warning:** the installer is not code-signed yet, so Windows may show *"Windows protected your PC"*. Click **More info → Run anyway**.
5. On the tasks page keep **Start Search Everything in the tray when I sign in to Windows** ticked (it is on by default) if you want it ready at every sign-in. It starts hidden in the tray, without opening a window. **Create a desktop shortcut** is optional and off by default.
6. Finish. The first scan takes from a few seconds to a few minutes depending on how many files you have.

What the installer sets up:

* the program in `C:\Program Files\EverythingRust\`
* a Start-menu entry (and optionally a desktop shortcut)
* a scheduled task **Everything Rust Indexer** (starts the background indexer at sign-in with administrator rights, no prompt each time)
* the start-with-Windows entry (can be switched off later in *Options → General*)

> The folder and task still use the old working name `EverythingRust`. They are kept on purpose so upgrades keep your settings and index.

## Option B: portable exe

Download **`SearchEverything-portable.exe`** and run it from anywhere. It works without the installer, but there is **no background indexer with administrator rights and no start-with-Windows**, so NTFS drives are not indexed live. Use the installer for the full experience.

## First start

* The window opens, the index is built in the background, and the status bar shows *Ready* when done.
* Press **Ctrl+Alt+Space** at any time to show or hide the window. Closing the window keeps it running in the tray; use **File → Exit** or the tray menu to quit.
* Google Drive for desktop (the `G:` drive) is found automatically and searched like a normal drive. To also search online-only and shared files, connect your accounts: [CLOUD-SETUP.md](CLOUD-SETUP.md).

## Update

From version 0.6.0 the program finds new versions itself: press **Update now** in the blue bar, or *Help → Check for Updates*. Versions before 0.6.0 cannot do this, so install 0.6.0 once by hand: run the new installer over the old one. Settings, tabs and the index are kept. Details: [UPDATES.md](UPDATES.md).

## Uninstall

*Settings → Apps → Installed apps → Search Everything → Uninstall.*
Your settings and index stay in `%APPDATA%\EverythingRust`; delete that folder if you want them gone.

## Where things are stored

| What | Where |
|---|---|
| Settings, tabs, index files | `%APPDATA%\EverythingRust\` |
| Cloud sign-in tokens | `%APPDATA%\EverythingRust\`, encrypted with Windows DPAPI (only your Windows account can read them) |
| Optional AI engine, model and index | `%LOCALAPPDATA%\SearchEverything\ai\` (removed by the uninstaller) |
| Program | `C:\Program Files\EverythingRust\` |

Nothing about your files is uploaded. The only network traffic is the daily question to GitHub for a new version (can be switched off in *Options → General*), the optional AI download, and the optional cloud-drive sync, directly to Google, Microsoft or Dropbox.

## Troubleshooting

| Problem | Fix |
|---|---|
| Nothing from drive `C:` shows up | The live NTFS index needs the administrator indexer. Re-run the installer, or *Options → Indexes → Force full rebuild*. |
| Results look old | *Options → Indexes → Re-scan now* (or Ctrl+F5). |
| Hotkey does nothing | Another program may own Ctrl+Alt+Space. Turn it off in *Options → General*. |
| It uses CPU while I work | Re-scans pause automatically when the PC is busy. Lower the threshold in *Options → Indexes → Keep the PC fast*. |
| Cloud sign-in fails | See [CLOUD-SETUP.md](CLOUD-SETUP.md) and open an issue with the message shown. |
