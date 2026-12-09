[Setup]
AppId=BlackPearl.MeshVPN
AppName=Black Pearl
AppVersion=0.6.0
DefaultDirName={autopf}\Black Pearl
DefaultGroupName=Black Pearl
OutputDir=.
OutputBaseFilename=Black-Pearl-Setup
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayName=Black Pearl
CloseApplications=yes
RestartApplications=no
[Files]
Source: "dist\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs
[Icons]
Name: "{group}\Black Pearl"; Filename: "{sys}\cmd.exe"; Parameters: "/c ""{app}\Start.cmd"""; WorkingDir: "{app}"
Name: "{autodesktop}\Black Pearl"; Filename: "{sys}\cmd.exe"; Parameters: "/c ""{app}\Start.cmd"""; WorkingDir: "{app}"; Tasks: desktopicon
[Tasks]
Name: desktopicon; Description: "Create a desktop shortcut"; Flags: unchecked
[Run]
Filename: "{sys}\cmd.exe"; Parameters: "/c ""{app}\Start.cmd"""; WorkingDir: "{app}"; Description: "Launch Black Pearl"; Flags: postinstall nowait skipifsilent
