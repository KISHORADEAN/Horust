#ifndef AppVersion
  #error "Pass AppVersion from Cargo.toml"
#endif
#ifndef SourceDir
  #define SourceDir "..\..\dist\Horust-" + AppVersion + "-windows-x64"
#endif

[Setup]
AppId={{8E9A7B2C-4F1D-4C6A-9E3B-1A5D7F8C2E40}
AppName=Horust
AppVersion={#AppVersion}
AppPublisher=Horust Contributors
AppPublisherURL=https://github.com/KISHORADEAN/Horust
DefaultDirName={localappdata}\Programs\Horust
DefaultGroupName=Horust
AllowNoIcons=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64
ArchitecturesInstallIn64BitMode=x64
OutputBaseFilename=Horust-windows-x64-setup
VersionInfoVersion={#AppVersion}.0
VersionInfoCompany=Horust Contributors
VersionInfoDescription=Horust Setup
CloseApplications=yes
RestartApplications=no
Uninstallable=yes
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ChangesEnvironment=yes
UninstallDisplayIcon={app}\horust.exe

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked
Name: "addtopath"; Description: "Add horust and horust-mcp to user PATH"

[Files]
Source: "{#SourceDir}\horust.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\horust-mcp.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\NOTICE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\docs\MCP.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#SourceDir}\docs\DISTRIBUTION.md"; DestDir: "{app}\docs"; Flags: ignoreversion

[Icons]
Name: "{group}\Horust"; Filename: "{app}\horust.exe"
Name: "{userdesktop}\Horust"; Filename: "{app}\horust.exe"; Tasks: desktopicon
Name: "{group}\Uninstall Horust"; Filename: "{uninstallexe}"

[Registry]
Root: HKCU; Subkey: "Software\Horust\Installer"; ValueType: string; ValueName: "AddedPath"; ValueData: "{app}"; Tasks: addtopath
Root: HKCU; Subkey: "Environment"; ValueType: expandsz; ValueName: "Path"; ValueData: "{olddata};{app}"; Tasks: addtopath; Check: NeedsAddPath(ExpandConstant('{app}'))

[Run]
Filename: "{app}\horust.exe"; Description: "{cm:LaunchProgram,Horust}"; Flags: nowait postinstall skipifsilent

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
  Result := Pos(';' + Uppercase(Param) + ';', ';' + Uppercase(OrigPath) + ';') = 0;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  OrigPath: string;
  AppDir, AddedPath: string;
  Idx: Integer;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    if not RegQueryStringValue(HKEY_CURRENT_USER, 'Software\Horust\Installer', 'AddedPath', AddedPath) then
      exit;
    if CompareText(AddedPath, ExpandConstant('{app}')) <> 0 then
      exit;
    RegDeleteValue(HKEY_CURRENT_USER, 'Software\Horust\Installer', 'AddedPath');
    RegDeleteKeyIfEmpty(HKEY_CURRENT_USER, 'Software\Horust\Installer');
    if RegQueryStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', OrigPath) then
    begin
      AppDir := ExpandConstant('{app}');
      Idx := Pos(';' + Uppercase(AppDir) + ';', ';' + Uppercase(OrigPath) + ';');
      while Idx > 0 do
      begin
        if Idx = 1 then
        begin
          Delete(OrigPath, 1, Length(AppDir));
          if (Length(OrigPath) > 0) and (OrigPath[1] = ';') then
            Delete(OrigPath, 1, 1);
        end
        else
          Delete(OrigPath, Idx - 1, Length(AppDir) + 1);
        Idx := Pos(';' + Uppercase(AppDir) + ';', ';' + Uppercase(OrigPath) + ';');
      end;
      RegWriteExpandStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', OrigPath);
    end;
  end;
end;
