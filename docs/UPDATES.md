# Updates

## For users

Once a day the program asks GitHub for the newest release. If there is one, a blue bar offers **Update now**, **Skip this version** and **What is new**. Nothing is downloaded before you press **Update now**. You can also use *Help → Check for Updates*, or switch the daily check off in *Options → General*.

![](screenshots/09-update.png)

The file is compared with the SHA-256 that GitHub lists for it. If it does not match, it is deleted and not run.

* **Windows:** Windows asks for permission, the installer runs without its pages, and the program opens again. The portable program opens the download page instead.
* **macOS:** the app replaces itself and opens again. It must be in a folder you can write to, such as Applications. The app is not signed with an Apple Developer ID, so macOS may ask again for Full Disk Access or Keychain access after an update.
* Versions before 0.6.0 have no updater. Install 0.6.0 once by hand.

## For the maintainer: publish a new version

1. Change `version` in `ev-app/Cargo.toml` (for example to `0.6.1`) and run `cargo check`, so `Cargo.lock` follows.
2. Write the release notes in `docs/releases/0.6.1.md`.
3. Commit and push, then push a tag with the same number:
   ```
   git tag v0.6.1
   git push origin main v0.6.1
   ```

GitHub then builds the Windows installer and the universal Mac disk image, publishes the release, and updates an old copy on both systems as a test. See the **Actions** tab. Installed copies offer the new version within a day.

Do not rename `SearchEverything-Setup.exe` or `SearchEverything.dmg`: installed copies look for these names.
