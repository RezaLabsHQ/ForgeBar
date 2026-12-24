; Inno Setup script. Build with: iscc /DAppVersion=1.0.0 /DFileVersion=1.0.0 packaging\windows\forgebar.iss
; Installs for one user, so it never asks for admin rights.

[Setup]
AppId={{6D0B8C52-3C1E-4F0B-9A55-F0C6E5BA7A11}
AppName=ForgeBar
AppVersion={#AppVersion}
AppVerName=ForgeBar {#AppVersion}
AppPublisher=RezaLabsHQ
AppPublisherURL=https://github.com/RezaLabsHQ/ForgeBar
AppSupportURL=https://github.com/RezaLabsHQ/ForgeBar/issues
VersionInfoVersion={#FileVersion}
DefaultDirName={localappdata}\Programs\ForgeBar
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Windows 10 1803: the first version with the local sockets ForgeBar uses.
MinVersion=10.0.17134
DisableProgramGroupPage=yes
DisableDirPage=auto
LicenseFile=..\..\LICENSE
SetupIconFile=..\..\assets\logo\forgebar.ico
UninstallDisplayIcon={app}\forgebar.exe
OutputDir=..\..\dist
OutputBaseFilename=ForgeBar-windows-x64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Files]
Source: "..\..\target\release\forgebar.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"
Source: "..\..\dist\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"

[Icons]
; The same file the app's own "Add to app menu" writes.
Name: "{userprograms}\ForgeBar"; Filename: "{app}\forgebar.exe"; Parameters: "--toggle"

[Registry]
; Launch at login is switched on by the app itself; this only cleans it up.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "ForgeBar"; Flags: dontcreatekey uninsdeletevalue

[Run]
Filename: "{app}\forgebar.exe"; Parameters: "--toggle"; Description: "Open ForgeBar"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\forgebar.exe"; Parameters: "--quit"; Flags: runhidden; RunOnceId: "quit"

[Code]
{ An update cannot replace a program that is running. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  if FileExists(ExpandConstant('{app}\forgebar.exe')) then
  begin
    Exec(ExpandConstant('{app}\forgebar.exe'), '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
    Sleep(1000);
  end;
  Result := '';
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if Step = usUninstall then
    Sleep(1000);
end;
