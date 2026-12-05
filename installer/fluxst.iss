; Inno Setup script for the Windows installer. CI passes /DVersion=x.y.z
#ifndef Version
  #define Version "0.0.0"
#endif

[Setup]
AppId={{8E6A4C35-1F0B-4B8B-9D7E-5F3C2A9B7D11}
AppName=Fluxst
AppVersion={#Version}
AppVerName=Fluxst {#Version}
AppPublisher=Scouted444
AppPublisherURL=https://github.com/Scouted444/fluxst
AppSupportURL=https://github.com/Scouted444/fluxst/issues
AppUpdatesURL=https://github.com/Scouted444/fluxst/releases
DefaultDirName={autopf}\Fluxst
DefaultGroupName=Fluxst
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
OutputDir=..\release
OutputBaseFilename=Fluxst-Setup-{#Version}-x64
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\fluxst.exe
UninstallDisplayName=Fluxst
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64
ArchitecturesInstallIn64BitMode=x64
CloseApplications=yes

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "startup"; Description: "Start Fluxst when I sign in to Windows"; GroupDescription: "Other:"; Flags: unchecked

[Files]
Source: "..\target\release\fluxst.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist

[Icons]
Name: "{group}\Fluxst"; Filename: "{app}\fluxst.exe"
Name: "{group}\Uninstall Fluxst"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Fluxst"; Filename: "{app}\fluxst.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Fluxst"; ValueData: """{app}\fluxst.exe"""; Flags: uninsdeletevalue; Tasks: startup

[Run]
Filename: "{app}\fluxst.exe"; Description: "{cm:LaunchProgram,Fluxst}"; Flags: nowait postinstall skipifsilent
