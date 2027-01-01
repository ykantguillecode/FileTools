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

; Entrada del menú contextual, una por extensión. En Windows 11 sale en «Mostrar más opciones».
; Windows abre un proceso por fichero; la app los agrupa.
#define Verb(str Ext) \
  'Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\.' + Ext + '\shell\FileTools"; ValueType: string; ValueData: "Convert with FileTools"; Flags: uninsdeletekey' + NewLine + \
  'Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\.' + Ext + '\shell\FileTools"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\filetools.ico"' + NewLine + \
  'Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\.' + Ext + '\shell\FileTools"; ValueType: string; ValueName: "MultiSelectModel"; ValueData: "Player"' + NewLine + \
  'Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\.' + Ext + '\shell\FileTools\command"; ValueType: string; ValueData: """{app}\filetools.exe"" ""%1"""'

[Registry]
#emit Verb("png")
#emit Verb("jpg")
#emit Verb("jpeg")
#emit Verb("webp")
#emit Verb("tif")
#emit Verb("tiff")
#emit Verb("bmp")
#emit Verb("gif")
#emit Verb("ico")
#emit Verb("avif")
#emit Verb("mp4")
#emit Verb("mkv")
#emit Verb("mov")
#emit Verb("webm")
#emit Verb("avi")
#emit Verb("m4v")
#emit Verb("mpg")
#emit Verb("mpeg")
#emit Verb("wmv")
#emit Verb("flv")
#emit Verb("ts")
#emit Verb("mp3")
#emit Verb("wav")
#emit Verb("flac")
#emit Verb("ogg")
#emit Verb("oga")
#emit Verb("opus")
#emit Verb("m4a")
#emit Verb("aac")
#emit Verb("wma")
#emit Verb("aiff")
#emit Verb("aif")
#emit Verb("pdf")
#emit Verb("docx")
#emit Verb("pptx")
#emit Verb("xlsx")
#emit Verb("xls")
#emit Verb("html")
#emit Verb("htm")
#emit Verb("epub")
#emit Verb("csv")
#emit Verb("json")
#emit Verb("xml")
#emit Verb("txt")
#emit Verb("md")
#emit Verb("msg")
#emit Verb("zip")

[Run]
Filename: "{app}\filetools.exe"; Description: "{cm:LaunchProgram,FileTools}"; Flags: nowait postinstall skipifsilent
