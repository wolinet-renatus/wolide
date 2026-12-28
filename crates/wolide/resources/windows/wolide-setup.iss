; Wolide Windows x64 Installer (Inno Setup 6)
; Produces Wolide-Setup-<Version>-x86_64.exe

#ifndef Version
  #define Version "1.0.0"
#endif
#ifndef SourceExe
  #define SourceExe "..\..\..\..\target\x86_64-pc-windows-msvc\release\wolide.exe"
#endif
#ifndef OutputDir
  #define OutputDir "..\..\..\..\dist\release"
#endif
#ifndef IconPath
  #define IconPath "app-icon.ico"
#endif

[Setup]
AppId={{8F3B4D21-7C1E-4A93-B21F-9E44C61A80E2}
AppName=Wolide
AppVerName=Wolide {#Version}
AppPublisher=Wolinet Technology
AppPublisherURL=https://wolide.wolinet.com/
AppSupportURL=https://docs.wolinet.com/
AppUpdatesURL=https://releases.wolinet.com/wolide/
DefaultDirName={localappdata}\Programs\Wolide
DefaultGroupName=Wolide
DisableProgramGroupPage=yes
AllowNoIcons=yes
OutputDir={#OutputDir}
OutputBaseFilename=Wolide-Setup-{#Version}-x86_64
SetupIconFile={#IconPath}
UninstallDisplayIcon={app}\wolide.exe
UninstallDisplayName=Wolide
Compression=lzma2/normal
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
ChangesEnvironment=yes
ChangesAssociations=yes
CloseApplications=force
MinVersion=10.0.17763
AppVersion={#Version}
VersionInfoVersion={#Version}
VersionInfoCompany=Wolinet Technology
VersionInfoDescription=Wolide Sovereign AI Code Editor Installer

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop shortcut"; GroupDescription: "Additional shortcuts:"
Name: "addtopath"; Description: "Add &wolide to PATH (recommended)"; GroupDescription: "System integration:"
Name: "contextmenu"; Description: "Add ""Open with Wolide"" to Windows Explorer context menu"; GroupDescription: "System integration:"

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "wolide.exe"; Flags: ignoreversion

[Icons]
Name: "{group}\Wolide"; Filename: "{app}\wolide.exe"
Name: "{group}\Uninstall Wolide"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Wolide"; Filename: "{app}\wolide.exe"; Tasks: desktopicon

[Registry]
; Register wolide:// URL scheme for WolID SSO callbacks & deep links
Root: HKCU; Subkey: "Software\Classes\wolide"; ValueType: string; ValueName: ""; ValueData: "URL:Wolide Protocol"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\wolide"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\wolide\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\wolide.exe"",0"
Root: HKCU; Subkey: "Software\Classes\wolide\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\wolide.exe"" ""%1"""

; Explorer context menu: Open with Wolide
Root: HKCU; Subkey: "Software\Classes\*\shell\Wolide"; ValueType: string; ValueName: ""; ValueData: "Open with Wolide"; Flags: uninsdeletekey; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\*\shell\Wolide"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\wolide.exe"",0"; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\*\shell\Wolide\command"; ValueType: string; ValueName: ""; ValueData: """{app}\wolide.exe"" ""%1"""; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\Directory\shell\Wolide"; ValueType: string; ValueName: ""; ValueData: "Open Folder in Wolide"; Flags: uninsdeletekey; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\Directory\shell\Wolide"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\wolide.exe"",0"; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\Directory\shell\Wolide\command"; ValueType: string; ValueName: ""; ValueData: """{app}\wolide.exe"" ""%V"""; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\Wolide"; ValueType: string; ValueName: ""; ValueData: "Open Folder in Wolide"; Flags: uninsdeletekey; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\Wolide"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\wolide.exe"",0"; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\Wolide\command"; ValueType: string; ValueName: ""; ValueData: """{app}\wolide.exe"" ""%V"""; Tasks: contextmenu

; Add install directory to user PATH
Root: HKCU; Subkey: "Environment"; ValueType: expandsz; ValueName: "Path"; ValueData: "{olddata};{app}"; Check: NeedsAddPath(ExpandConstant('{app}')); Tasks: addtopath

[Run]
Filename: "{app}\wolide.exe"; Description: "Launch Wolide"; Flags: nowait postinstall skipifsilent

[Code]
function NeedsAddPath(Param: string): boolean;
var
  OrigPath: string;
begin
  if not RegQueryStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', OrigPath) then
  begin
    Result := True;
    exit;
  end;
  Result := Pos(';' + UpperCase(Param) + ';', ';' + UpperCase(OrigPath) + ';') = 0;
end;
