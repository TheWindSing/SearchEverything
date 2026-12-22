; Search Everything (powered by Rust) - installer (Inno Setup 6).  Needs admin once: the background indexer runs elevated (scheduled task)
; so it can read the NTFS file table and follow changes live, like the original Everything service.
#define AppName "Search Everything"
#ifndef AppVer
  #define AppVer "0.6.0"
#endif
#define Publisher "Dr. Ahmed Mortuza Saleque"
#define Task "Everything Rust Indexer"

[Setup]
AppId={{3C0D6F0A-6B1B-4F43-9D2E-5A8E4D7C1F22}
AppName={#AppName}
AppVersion={#AppVer}
AppPublisher={#Publisher}
AppComments=Instant file search, powered by Rust
AppCopyright=Copyright (C) {#Publisher}
VersionInfoVersion={#AppVer}.0
VersionInfoCompany={#Publisher}
VersionInfoProductName={#AppName}
VersionInfoDescription={#AppName} Setup
DefaultDirName={autopf}\EverythingRust
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=dist
OutputBaseFilename=SearchEverything-Setup
SetupIconFile=ev-app\app.ico
UninstallDisplayIcon={app}\EverythingRust.exe
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern

[Files]
Source: "target\release\EverythingRust.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "THIRD-PARTY-NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\EverythingRust.exe"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\EverythingRust.exe"; Tasks: desktopicon

[InstallDelete]
Type: files; Name: "{autoprograms}\Everything Rust.lnk"
Type: files; Name: "{autodesktop}\Everything Rust.lnk"

[Messages]
WelcomeLabel2=This will install [name/ver] (powered by Rust) on your computer.%n%nInstant file search for your PC and your Google Drive, OneDrive and Dropbox. It is designed to use very little memory and CPU, and it pauses re-scans while the PC is busy.

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked
Name: "startup"; Description: "Start Search Everything in the tray when I sign in to Windows"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "EverythingRust"; ValueData: """{app}\EverythingRust.exe"" --background"; Tasks: startup; Flags: uninsdeletevalue

[Run]
Filename: "schtasks.exe"; Parameters: "/Create /F /TN ""{#Task}"" /SC ONLOGON /RL HIGHEST /TR ""\""{app}\EverythingRust.exe\"" --daemon"""; Flags: runhidden; StatusMsg: "Registering the background indexer..."
Filename: "schtasks.exe"; Parameters: "/Run /TN ""{#Task}"""; Flags: runhidden
Filename: "{app}\EverythingRust.exe"; Description: "Open {#AppName}"; Flags: nowait postinstall skipifsilent
; after an update from inside the program: open the new version again, as the normal user
Filename: "{app}\EverythingRust.exe"; Flags: nowait runasoriginaluser; Check: WizardSilent

[UninstallRun]
Filename: "schtasks.exe"; Parameters: "/End /TN ""{#Task}"""; Flags: runhidden; RunOnceId: "EndTask"
Filename: "schtasks.exe"; Parameters: "/Delete /F /TN ""{#Task}"""; Flags: runhidden; RunOnceId: "DelTask"
Filename: "taskkill.exe"; Parameters: "/F /IM EverythingRust.exe"; Flags: runhidden; RunOnceId: "Kill"

[UninstallDelete]
; the optional AI engine, model and index (never the user's own files)
Type: filesandordirs; Name: "{localappdata}\SearchEverything\ai"
Type: dirifempty; Name: "{localappdata}\SearchEverything"

[Code]
function InitializeSetup(): Boolean;
var rc: Integer;
begin
  Exec('taskkill.exe', '/F /IM EverythingRust.exe', '', SW_HIDE, ewWaitUntilTerminated, rc);
  Result := True;
end;
