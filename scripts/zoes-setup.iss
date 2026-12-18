; Per-user Windows installer for the Zoes desktop, no admin needed. scripts/release-desktop.sh builds it with Inno Setup 6:
; ZOES_VERSION=0.1.0 ZOES_SOURCE=<unpacked Zoes folder> ZOES_OUT=<dir> iscc scripts/zoes-setup.iss
; Settings come through the environment because Git Bash rewrites iscc's /D and /O arguments into paths.
#define Version GetEnv("ZOES_VERSION")
; The release bundle id and daemon label from crates/channel; the app names its Start menu shortcut and Run key by the id.
#define BundleId "dev.mingo.anywhere"
#define Label "dev.mingo.anywhere.pocketd"

[Setup]
AppId={#BundleId}
AppName=Zoes
AppVersion={#Version}
AppPublisher=Minh Ngo
AppPublisherURL=https://zoes.dev
DefaultDirName={localappdata}\Programs\Zoes
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#GetEnv("ZOES_OUT")}
OutputBaseFilename=Zoes-windows-amd64-setup
SetupIconFile=..\packages\desktop\assets\AppIcon.ico
UninstallDisplayIcon={app}\pocket-desktop.exe
UninstallDisplayName=Zoes
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
CloseApplications=yes
RestartApplications=no

[Files]
Source: "{#GetEnv("ZOES_SOURCE")}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
; The same file the app rewrites each launch, so there is one entry, and the same AppUserModelID, so the taskbar groups under it.
Name: "{userprograms}\Zoes"; Filename: "{app}\pocket-desktop.exe"; AppUserModelID: "{#BundleId}"

[Registry]
; Only "Open at login" writes this value; removed with the app.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "{#BundleId}"; Flags: dontcreatekey uninsdeletevalue

[Run]
; Points the scheduled task at this folder and starts it, also after an update ended it.
Filename: "{app}\pocketd.exe"; Parameters: "service install --label {#Label}"; Flags: runhidden; StatusMsg: "Starting Zoes's background service..."
Filename: "{app}\pocket-desktop.exe"; Description: "Open Zoes"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; Ends pocketd and the agents and terminals it runs, then deletes the task. pocketd's home stays.
Filename: "{app}\pocketd.exe"; Parameters: "service uninstall --label {#Label}"; Flags: runhidden; RunOnceId: "service"

[Code]
// An update the app started (/relaunch=1, crates/updater) runs silent, so "Open Zoes" above skips it. The app has quit by
// then, so it opens again here, on the new version or, when PrepareToInstall gave up, the old one. A failed install
// skipped [Run], so the task that PrepareToInstall ended is started again first.
procedure DeinitializeSetup();
var
  Code: Integer;
begin
  if WizardSilent and (ExpandConstant('{param:relaunch|0}') = '1') then
  try
    Exec('schtasks.exe', '/Run /TN {#Label}', '', SW_HIDE, ewWaitUntilTerminated, Code);
    Exec(ExpandConstant('{app}\pocket-desktop.exe'), '', '', SW_SHOWNORMAL, ewNoWait, Code);
  except
  end;
end;

// The running pocketd holds pocketd.exe open. /End ends only the process the task started, so like bootstrap.ps1 this
// also stops a pocketd running from this folder and waits for it, closing its terminals as a host update does.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Exe, Ps: String;
  Code: Integer;
begin
  Result := '';
  Exe := ExpandConstant('{app}\pocketd.exe');
  if not FileExists(Exe) then
    Exit;
  StringChangeEx(Exe, '''', '''''', True);
  Ps := 'schtasks.exe /End /TN {#Label} 2>&1 | Out-Null; $exe = ''' + Exe + '''; $deadline = (Get-Date).AddSeconds(15); ' +
    'while ($p = Get-Process pocketd -ErrorAction SilentlyContinue | Where-Object Path -eq $exe) { ' +
    'if ((Get-Date) -gt $deadline) { exit 1 }; $p | Stop-Process -Force -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 300 }';
  if not Exec('powershell.exe', '-NoProfile -NonInteractive -Command "' + Ps + '"', '', SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then
    Result := 'Zoes''s background service, pocketd, didn''t stop within 15 seconds. End pocketd.exe in Task Manager, then run the installer again.';
end;
