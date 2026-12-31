; Portfolio Console for Windows - Inno Setup script
;
; Build (CI does this in release.yml):
;   iscc /DAppVersion=0.3.0 /DAppDir=<staged PortfolioAI folder> /DOutDir=<dist> portfolio-console.iss
; AppDir is the same folder that goes into the ZIP, plus python\ from
; packaging/bundle-python.sh, so no separate Python install is needed.
;
; Installs for the current user only (no admin prompt) into
; %LOCALAPPDATA%\Programs\Portfolio Console. The app keeps its settings,
; keys, reports and history in that folder; uninstalling removes the program
; and the bundled Python but leaves those files, so a reinstall keeps them.

#define AppName "Portfolio Console"
#ifndef AppVersion
  #define AppVersion "0.3.0"
#endif
#define AppPublisher "DracieVajko"
#define AppURL "https://github.com/DracieVajko/Trading212-AI-Assistant"
#define AppExe "Portfolio Console.exe"
#define Root SourcePath + "..\..\"
#ifndef AppDir
  #define AppDir Root + "dist\PortfolioAI"
#endif
; /DCompression=none gives a quick local test build.
#ifndef Compression
  #define Compression "lzma2/max"
#endif
#ifndef OutDir
  #define OutDir Root + "dist"
#endif

[Setup]
AppId={{5B8E2D71-3C4A-4F9B-9E61-7A2D0C8F4E13}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}/issues
AppUpdatesURL={#AppURL}/releases
VersionInfoVersion={#AppVersion}
VersionInfoProductName={#AppName}
UninstallDisplayName={#AppName}
UninstallDisplayIcon={app}\{#AppExe}
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
DisableDirPage=auto
LicenseFile={#Root}..\..\LICENSE
OutputDir={#OutDir}
OutputBaseFilename=portfolio-console-{#AppVersion}-windows-x86_64-setup
SetupIconFile={#Root}assets\icon.ico
Compression={#Compression}
SolidCompression=yes
WizardStyle=modern
MinVersion=10.0
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Per user: no admin rights, and the in-app updater can write to the folder.
PrivilegesRequired=lowest
; The app hides to the tray when asked to close, so an update has to insist.
CloseApplications=force
RestartApplications=no
ChangesEnvironment=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "slovak"; MessagesFile: "compiler:Languages\Slovak.isl"

[CustomMessages]
english.DesktopIcon=Create a desktop shortcut
slovak.DesktopIcon=Vytvoriť odkaz na ploche
english.Shortcuts=Shortcuts:
slovak.Shortcuts=Odkazy:
english.AutoStart=Start Portfolio Console when I sign in
slovak.AutoStart=Spustiť Portfolio Console po prihlásení
english.Startup=Startup:
slovak.Startup=Spúšťanie:
english.AddPath=Add the portfolio-ai command (for AI agents) to my PATH
slovak.AddPath=Pridať príkaz portfolio-ai (pre AI agentov) do PATH
english.Agents=AI agents:
slovak.Agents=AI agenti:
english.Launch=Start Portfolio Console
slovak.Launch=Spustiť Portfolio Console

[Tasks]
Name: "desktopicon"; Description: "{cm:DesktopIcon}"; GroupDescription: "{cm:Shortcuts}"; Flags: unchecked
Name: "addtopath"; Description: "{cm:AddPath}"; GroupDescription: "{cm:Agents}"; Flags: unchecked
Name: "startupicon"; Description: "{cm:AutoStart}"; GroupDescription: "{cm:Startup}"; Flags: unchecked

[Files]
Source: "{#AppDir}\*"; DestDir: "{app}"; Excludes: "__pycache__,*.pyc"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
; Same names and arguments as the entries the app makes itself (Settings >
; Startup / system search), so the app sees them as its own and never adds a
; second one.
Name: "{userprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; Parameters: "--repo ""{app}"""; WorkingDir: "{app}"
Name: "{userstartup}\{#AppName}"; Filename: "{app}\{#AppExe}"; Parameters: "--repo ""{app}"""; WorkingDir: "{app}"; Tasks: startupicon
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Parameters: "--repo ""{app}"""; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Parameters: "--repo ""{app}"""; Description: "{cm:Launch}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; Stop the scheduled-analysis watchdog and the app before removing files.
Filename: "{app}\python\python.exe"; Parameters: """{app}\scripts\watchdog.py"" stop"; WorkingDir: "{app}"; Flags: runhidden skipifdoesntexist; RunOnceId: "stopWatchdog"
Filename: "{sys}\taskkill.exe"; Parameters: "/IM ""{#AppExe}"" /F"; Flags: runhidden; RunOnceId: "stopApp"

[UninstallDelete]
; "watchdog.py stop" above leaves this flag behind.
Type: files; Name: "{app}\runtime\watchdog.stop"
Type: dirifempty; Name: "{app}\runtime"
; The bundled runtime, including packages added later (e.g. Playwright).
Type: filesandordirs; Name: "{app}\python"
Type: filesandordirs; Name: "{app}\.update-*"
Type: files; Name: "{app}\*.old"
Type: dirifempty; Name: "{app}"

[Registry]
; Per-user PATH entry for portfolio-ai.exe (agent CLI); removed on uninstall.
Root: HKCU; Subkey: "Environment"; ValueType: expandsz; ValueName: "Path"; ValueData: "{olddata};{app}"; Tasks: addtopath; Check: NeedsAddPath(ExpandConstant('{app}'))

[Code]
function NeedsAddPath(Dir: String): Boolean;
var
  Current: String;
begin
  if not RegQueryStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', Current) then
  begin
    Result := True;
    Exit;
  end;
  Result := Pos(';' + Lowercase(Dir) + ';', ';' + Lowercase(Current) + ';') = 0;
end;

procedure RemoveFromPath(Dir: String);
var
  Current, Needle: String;
  P: Integer;
begin
  if not RegQueryStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', Current) then
    Exit;
  Needle := ';' + Lowercase(Dir) + ';';
  Current := ';' + Current + ';';
  P := Pos(Needle, Lowercase(Current));
  if P = 0 then
    Exit;
  Delete(Current, P, Length(Needle) - 1);
  Current := Copy(Current, 2, Length(Current) - 2);
  RegWriteExpandStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', Current);
end;

{ Entries the app or its scripts may have created after installation
  (sign-in, search, watchdog). They are removed only when they point into
  this installation, so a second, portable copy keeps its own entries. }
procedure RemoveOwnShortcut(const Path: String);
var
  Shell, Link: Variant;
  App, Target, Args: String;
begin
  if not FileExists(Path) then
    Exit;
  App := Lowercase(ExpandConstant('{app}'));
  try
    Shell := CreateOleObject('WScript.Shell');
    Link := Shell.CreateShortcut(Path);
    Target := Link.TargetPath;
    Args := Link.Arguments;
    Target := Lowercase(Target);
    Args := Lowercase(Args);
    Log('Shortcut ' + Path + ' -> ' + Target + ' ' + Args);
    if (App <> '') and ((Pos(App, Target) > 0) or (Pos(App, Args) > 0)) then
    begin
      Log('Removing ' + Path);
      DeleteFile(Path);
    end;
  except
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
  begin
    RemoveOwnShortcut(ExpandConstant('{userstartup}\{#AppName}.lnk'));
    RemoveOwnShortcut(ExpandConstant('{userstartup}\PortfolioAI-Watchdog.lnk'));
    RemoveOwnShortcut(ExpandConstant('{userprograms}\{#AppName}.lnk'));
    RemoveOwnShortcut(ExpandConstant('{autodesktop}\{#AppName}.lnk'));
    RemoveFromPath(ExpandConstant('{app}'));
  end;
end;
