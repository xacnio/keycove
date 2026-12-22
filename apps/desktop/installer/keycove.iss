; Copyright (C) 2026 Alperen Çetin (xacnio)
; SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
;
; Windows setup (Inno Setup 6.6 or later) for the folder scripts/package.ps1 lays out. Built by
; scripts/windows-installer.ps1:
;   ISCC /DAppVersion=1.2.3 /DArch=x64|arm64 /DSourceDir=<folder> /DOutputDir=<folder> keycove.iss
; The pictures in art\ come from art\art.html (scripts/installer_art.py).

#ifndef AppVersion
  #error AppVersion is not defined (see scripts/windows-installer.ps1)
#endif
#ifndef Arch
  #error Arch is not defined
#endif
#ifndef SourceDir
  #error SourceDir is not defined
#endif
#ifndef OutputDir
  #define OutputDir "."
#endif

#define AppName "Keycove"
#define AppExe "keycove.exe"
; Matches the app's own toast registration (notify.rs), so notifications belong to the Start menu entry.
#define AppUserModelId "dev.xacnio.Keycove"

[Setup]
AppId={{535C790B-A3CE-474B-8019-C8F7DBD3FD98}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=xacnio
AppPublisherURL=https://keycove.xacnio.dev/
AppSupportURL=mailto:keycove@xacnio.dev
AppUpdatesURL=https://github.com/xacnio/keycove/releases
AppCopyright=© 2026 Alperen Çetin
VersionInfoVersion={#AppVersion}.0
VersionInfoCompany=xacnio
VersionInfoDescription={#AppName} setup
VersionInfoProductName={#AppName}
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
DisableWelcomePage=no
DisableDirPage=auto
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
; Per user by default (no admin prompt); the dialog offers an install for all users.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
MinVersion=10.0
#if Arch == "arm64"
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
#else
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#endif
OutputDir={#OutputDir}
OutputBaseFilename=Keycove-windows-{#Arch}-setup
Compression=lzma2/max
SolidCompression=yes
SetupIconFile=..\assets\keycove.ico
; Keycove's own look: dark, with the glow and grid of its site and app.
WizardStyle=modern dark hidebevels
WizardImageFile=art\sidebar-202.png,art\sidebar-336.png,art\sidebar-430.png
WizardSmallImageFile=art\small-58.png,art\small-97.png,art\small-124.png
WizardBackImageFile=art\back-596.png,art\back-994.png,art\back-1272.png
WizardImageBackColor=#0d0d14
WizardSmallImageBackColor=#0d0d14
WizardBackColor=#0d0d14
; Closes a running Keycove (and the browser's native host) through Restart Manager before replacing files.
CloseApplications=yes
RestartApplications=no
ShowLanguageDialog=auto

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "tr"; MessagesFile: "compiler:Languages\Turkish.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\keycove.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\keycove-host.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; AppUserModelID: "{#AppUserModelId}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#StringChange(AppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent
; The app's own updater (update.rs) runs the setup silently with /RELAUNCH=<argument> and quits; this opens
; it again with that argument (--background back in the tray).
Filename: "{app}\{#AppExe}"; Parameters: "{param:relaunch|}"; Flags: nowait runasoriginaluser; Check: Relaunch

; The vault and settings live in the user's AppData and stay after uninstall.

[Code]
function Relaunch: Boolean;
begin
  Result := ExpandConstant('{param:relaunch|}') <> '';
end;

{ What Keycove registers for the user when it runs: the browsers' native host, its links, its
  notifications and its start at sign-in. Removed with the app. }
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Browsers: array of String;
  I: Integer;
begin
  if CurUninstallStep <> usPostUninstall then Exit;
  Browsers := ['Google\Chrome', 'Microsoft\Edge', 'BraveSoftware\Brave-Browser', 'Chromium', 'Mozilla'];
  for I := 0 to GetArrayLength(Browsers) - 1 do
    RegDeleteKeyIncludingSubkeys(HKEY_CURRENT_USER, 'Software\' + Browsers[I] + '\NativeMessagingHosts\com.keycove.host');
  RegDeleteKeyIncludingSubkeys(HKEY_CURRENT_USER, 'Software\Classes\cloudkit-icloud.dev.xacnio.keycove');
  RegDeleteKeyIncludingSubkeys(HKEY_CURRENT_USER, 'Software\Classes\keycove');
  RegDeleteKeyIncludingSubkeys(HKEY_CURRENT_USER, 'Software\Classes\AppUserModelId\{#AppUserModelId}');
  RegDeleteValue(HKEY_CURRENT_USER, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Keycove');
end;
