; Inno Setup script for the Windows installer. script/bundle-windows compiles it and passes
; AppVersion and OutputName, so the version is written only in Cargo.toml. Paths are relative to
; this directory, where script/make-icons writes AppIcon.ico.

#define AppName "Logseq Todo"
#define AppExe "logseq-todo.exe"

[Setup]
AppId={{0F356277-05E7-41F1-9960-283ECCA83E23}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=XiaoLuTech
AppPublisherURL=https://github.com/xiaolutech/logseq-todo
AppUpdatesURL=https://github.com/xiaolutech/logseq-todo/releases
VersionInfoVersion={#AppVersion}
; A per-user install needs no administrator rights; {autopf} is then %LOCALAPPDATA%\Programs.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
DefaultDirName={autopf}\{#AppName}
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; The exe carries no icon resource of its own, so the shortcut and the uninstall entry take the
; .ico script/make-icons generates.
UninstallDisplayIcon={app}\AppIcon.ico
SetupIconFile=AppIcon.ico
CloseApplications=yes
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
OutputDir=..\target\release
OutputBaseFilename={#OutputName}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "AppIcon.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\AppIcon.ico"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\AppIcon.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Parameters: "{code:LaunchArguments}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

[Code]
function LaunchArguments(Param: String): String;
var
  Graph: String;
begin
  Graph := ExpandConstant('{param:LogseqTodoGraph|}');
  Result := '';
  if Graph <> '' then
  begin
    if Graph[Length(Graph)] = '\' then
      Graph := Graph + '.';
    Result := '"' + Graph + '"';
  end;
end;
