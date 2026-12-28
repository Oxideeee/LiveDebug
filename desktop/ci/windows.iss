[Setup]
AppId=Oxideeee.LiveDebug.x64
AppName=LiveDebug
AppVersion={#Version}
DefaultDirName={localappdata}\Programs\LiveDebug
PrivilegesRequired=lowest
ArchitecturesAllowed=x64
ArchitecturesInstallIn64BitMode=x64
UninstallDisplayIcon={app}\LiveDebug.exe
Compression=lzma2
SolidCompression=yes

[Files]
Source: "{#Source}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{userprograms}\LiveDebug"; Filename: "{app}\LiveDebug.exe"; WorkingDir: "{app}"
