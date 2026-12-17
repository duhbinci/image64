; Inno Setup script. Build with: iscc /DAppVersion=1.0.0 /DSourceExe=..\target\release\image64-tray.exe installer\Image64Tray.iss
#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceExe
  #define SourceExe "..\target\release\image64-tray.exe"
#endif

[Setup]
AppId={{6B0F7C0E-3C55-4C8E-9B1B-5E1D2B7A4F10}
AppName=Image64 Tray
AppVersion={#AppVersion}
AppPublisher=Image64
DefaultDirName={autopf}\Image64 Tray
DefaultGroupName=Image64 Tray
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\installer-out
OutputBaseFilename=Image64Tray-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\image64-tray.exe
SetupIconFile=..\assets\icon.ico
CloseApplications=yes

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "image64-tray.exe"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Image64 Tray"; Filename: "{app}\image64-tray.exe"

[Run]
Filename: "{app}\image64-tray.exe"; Description: "Start Image64 Tray"; Flags: nowait postinstall skipifsilent

[Code]
// "Start at login" is switched on from the tray menu, so the installer never created
// the Run value. Remove it on uninstall so Windows doesn't try to start a missing exe.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    RegDeleteValue(HKEY_CURRENT_USER, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Image64 Tray');
end;
