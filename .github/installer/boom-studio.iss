#ifndef AppVersion
  #define AppVersion "1.0.0"
#endif
#ifndef ArchName
  #define ArchName "x86_64"
#endif
#ifndef SourceExe
  #define SourceExe "Boom Studio.exe"
#endif
#ifndef OutputName
  #define OutputName "BoomStudio-Setup-x86_64"
#endif

[Setup]
AppId={{B4A1E92D-6C37-4F8B-9D15-3E8A72C04B10}
AppName=Boom Live Wallpaper Studio
AppVersion={#AppVersion}
AppPublisher=Boom Studio
AppPublisherURL=https://github.com/Bas1cVisuals/Boom-Studio
AppSupportURL=https://github.com/Bas1cVisuals/Boom-Studio/issues
AppUpdatesURL=https://github.com/Bas1cVisuals/Boom-Studio/releases
DefaultDirName={autopf}\Boom Studio
DefaultGroupName=Boom Studio
AllowNoIcons=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
OutputDir=.
OutputBaseFilename={#OutputName}
SetupIconFile=..\..\src\ui\boom.ico
UninstallDisplayIcon={app}\Boom Studio.exe
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
AppMutex=Local\AurapaperSingleInstanceMutex
#if ArchName == "arm64"
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
#else
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#endif

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "startup"; Description: "Launch Boom Live Wallpaper Studio automatically when Windows starts"; GroupDescription: "Startup:"

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "Boom Studio.exe"; Flags: ignoreversion

[Icons]
Name: "{group}\Boom Live Wallpaper Studio"; Filename: "{app}\Boom Studio.exe"; IconFilename: "{app}\Boom Studio.exe"
Name: "{group}\Uninstall Boom Studio"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Boom Live Wallpaper Studio"; Filename: "{app}\Boom Studio.exe"; IconFilename: "{app}\Boom Studio.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Boom Live Wallpaper Studio"; ValueData: """{app}\Boom Studio.exe"" --minimized"; Flags: uninsdeletevalue; Tasks: startup

[Run]
Filename: "{app}\Boom Studio.exe"; Description: "{cm:LaunchProgram,Boom Live Wallpaper Studio}"; Flags: nowait postinstall skipifsilent
