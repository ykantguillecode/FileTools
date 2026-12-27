; Instalador de Windows. Uso: ISCC /DVersion=x.y.z packaging\filetools.iss
[Setup]
AppId={{2C9E1F74-8A3D-4B6E-B1F2-7D4A0C5E9A18}
AppName=FileTools
AppVersion={#Version}
AppPublisher=ykantguillecode
AppPublisherURL=https://github.com/ykantguillecode/FileTools
DefaultDirName={autopf}\FileTools
DisableProgramGroupPage=yes
; Sin permisos de administrador salvo que el usuario elija instalar para todos.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
LicenseFile=..\LICENSE
SetupIconFile=..\dist\filetools.ico
UninstallDisplayIcon={app}\filetools.ico
OutputDir=..\dist
OutputBaseFilename=FileTools-{#Version}-setup-x64
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "..\target\release\filetools.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\filetools.ico"; DestDir: "{app}"
Source: "..\LICENSE"; DestDir: "{app}"
Source: "..\assets\fonts\OFL-1.1.txt"; DestDir: "{app}"

[Icons]
Name: "{autoprograms}\FileTools"; Filename: "{app}\filetools.exe"; IconFilename: "{app}\filetools.ico"
Name: "{autodesktop}\FileTools"; Filename: "{app}\filetools.exe"; IconFilename: "{app}\filetools.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\filetools.exe"; Description: "{cm:LaunchProgram,FileTools}"; Flags: nowait postinstall skipifsilent
