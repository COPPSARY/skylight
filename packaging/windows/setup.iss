; One file that installs, updates and removes the app for the current user.
; Built by package.ps1, which passes the version and the folder of the programs.
; It does the same as install.ps1 and uninstall.ps1.

; Another name and id make a copy for trying it out.
#ifndef App
  #define App "Skylight"
  #define Id "6B0B7C52-6C0E-4E0B-9C55-0F3D7A3B8E21"
#endif

[Setup]
AppId={{{#Id}}
AppName={#App}
AppVersion={#Version}
AppVerName={#App} {#Version}
VersionInfoVersion={#Version}
VersionInfoCompany=COPPSARY
VersionInfoDescription=Skylight Setup
VersionInfoProductName=Skylight
VersionInfoCopyright=Copyright (c) 2026 The Skylight authors
DefaultDirName={localappdata}\{#App}
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
; What is sent online, before anything is installed. SignPath asks for this.
InfoBeforeFile=privacy.txt
; No administrator rights needed.
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
MinVersion=10.0.19041
ChangesEnvironment=yes
; The app is asked to close below, and opened again at the end.
CloseApplications=no
WizardStyle=modern dynamic
SetupIconFile=..\..\crates\skylight\assets\app.ico
UninstallDisplayIcon={app}\skylight.exe
UninstallDisplayName={#App}
Compression=lzma2/max
SolidCompression=yes
OutputDir=..\..\target
OutputBaseFilename={#App}Setup

[Messages]
WizardInfoBefore=Privacy
InfoBeforeLabel=What Skylight sends over the internet, and how to turn it off.
InfoBeforeClickLabel=Click Next to go on.
FinishedLabel=[name] is installed.%n%nIt asks before connecting to new AI tools. You can change your choice in settings under "AI tools".
FinishedLabelNoIcons=[name] is installed.%n%nIt asks before connecting to new AI tools. You can change your choice in settings under "AI tools".

[Tasks]
Name: startup; Description: "Open {#App} when I sign in"
Name: path; Description: "Add the ""sky"" command to terminals, to follow builds and tests on the island"
; Silent installs leave this as it is, unless they are run with /LYRICS=no.
Name: lyrics; Description: "Show synced lyrics. This sends the title and artist of your songs to lrclib.net"

[Files]
Source: "{#Built}\skylight.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Built}\skylight-hook.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Built}\sky.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}\licenses"; DestName: "skylight-license.txt"; Flags: ignoreversion
Source: "..\..\crates\skylight\assets\*-font-license.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "old-name.ps1"; Flags: dontcopy
Source: "path.ps1"; Flags: dontcopy

[Icons]
Name: "{userprograms}\{#App}"; Filename: "{app}\skylight.exe"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "{#App}"; ValueData: """{app}\skylight.exe"""; Tasks: startup; Flags: uninsdeletevalue

[Run]
Filename: "{app}\skylight.exe"; Description: "Open {#App}"; Flags: nowait postinstall skipifsilent
; Silent updates open it again if it was open.
Filename: "{app}\skylight.exe"; Flags: nowait; Check: WizardSilent and WasOpen

[UninstallRun]
; Takes our entries out of the AI tools' settings, and ends the voice chat sign-in.
Filename: "{app}\skylight.exe"; Parameters: "--disconnect"; RunOnceId: "Disconnect"; Flags: runhidden

[UninstallDelete]
Type: filesandordirs; Name: "{localappdata}\Skylight-update"
Type: filesandordirs; Name: "{localappdata}\Skylight-setup"

[Code]
const
  Running = 'SkylightSingleInstance';
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  CloseMessage = $0010;

var
  Open, Done: Boolean;

function WasOpen: Boolean;
begin
  Result := Open;
end;

{ Asks the app to close, the same way Windows does at sign-out. }
function CloseApp: Boolean;
var
  Window: HWND;
  I: Integer;
begin
  Window := FindWindowByClassName('SkylightInput');
  if Window <> 0 then
    PostMessage(Window, CloseMessage, 0, 0);
  for I := 1 to 50 do
  begin
    if not CheckForMutexes(Running) then
      Break;
    Sleep(100);
  end;
  Result := not CheckForMutexes(Running);
  { Its helper notices a moment later. }
  if Window <> 0 then
    Sleep(500);
end;

function Settings: String;
begin
  Result := ExpandConstant('{userappdata}\Skylight\settings.txt');
  if not FileExists(Result) then
    Result := ExpandConstant('{userappdata}\Dynamic Islet\settings.txt');
end;

{ True when the user switched off opening at sign-in, in the app. }
function StaysOff: Boolean;
var
  Lines: TArrayOfString;
  I: Integer;
  Line: String;
begin
  Result := False;
  if not LoadStringsFromFile(Settings, Lines) then
    Exit;
  for I := 0 to GetArrayLength(Lines) - 1 do
  begin
    Line := Lowercase(Lines[I]);
    StringChangeEx(Line, ' ', '', True);
    if Line = 'start_with_windows=no' then
      Result := True;
  end;
end;

{ Whether the app looks lyrics up online, which it does unless its settings say no. The last line counts. }
function LyricsOn: Boolean;
var
  Lines: TArrayOfString;
  I: Integer;
  Line: String;
begin
  Result := True;
  if not LoadStringsFromFile(Settings, Lines) then
    Exit;
  for I := 0 to GetArrayLength(Lines) - 1 do
  begin
    Line := Lines[I];
    StringChangeEx(Line, ' ', '', True);
    if (Line = 'lyrics=no') or (Line = 'lyrics=off') or (Line = 'lyrics=false') or (Line = 'lyrics=0') then
      Result := False
    else if (Line = 'lyrics=yes') or (Line = 'lyrics=on') or (Line = 'lyrics=true') or (Line = 'lyrics=1') then
      Result := True;
  end;
end;

{ Only adds a line, so that all else in the settings stays exactly as it is. The app goes by the last one. }
procedure SetLyrics(On: Boolean);
var
  Path, Value: String;
begin
  if On = LyricsOn then
    Exit;
  Path := Settings;
  { With only the old folder there, the app moves all of it over itself. The new one must not be there then. }
  if not FileExists(Path) and DirExists(ExpandConstant('{userappdata}\Skylight')) then
    Path := ExpandConstant('{userappdata}\Skylight\settings.txt')
  else if not FileExists(Path) and not DirExists(ExtractFileDir(Path)) then
    Path := ExpandConstant('{userappdata}\Skylight\settings.txt');
  if On then
    Value := 'yes'
  else
    Value := 'no';
  if not ForceDirectories(ExtractFileDir(Path)) or not SaveStringToFile(Path, #13#10 + 'lyrics = ' + Value + #13#10, True) then
    SuppressibleMsgBox('Your choice about lyrics was not saved. Please set it in the settings of Skylight.', mbError, MB_OK, IDOK);
end;

procedure InitializeWizard;
begin
  if StaysOff then
    WizardSelectTasks('!startup');
  { As it is in the app, not as it was ticked the last time. }
  if LyricsOn then
    WizardSelectTasks('lyrics')
  else
    WizardSelectTasks('!lyrics');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Open := CheckForMutexes(Running);
  if not CloseApp then
    Result := 'Skylight is still open. Please quit it with a right-click on the island, then try again.';
end;

procedure ClearStage(Stage: String);
begin
  DeleteFile(Stage + '\old-name.ps1');
  DeleteFile(Stage + '\path.ps1');
  RemoveDir(Stage);
end;

{ Takes away the install from when the app was called Dynamic Islet.
  The scripts are extracted only then, staged beside the install folder, and removed afterwards. }
procedure TakeOldName;
var
  Code: Integer;
  Stage, Hook: String;
begin
  Stage := ExpandConstant('{localappdata}\Skylight-setup');
  ClearStage(Stage);
  if not DirExists(ExpandConstant('{localappdata}\DynamicIslet')) then
    Exit;
  if not CreateDir(Stage) then
    RaiseException('Skylight was installed, but the old Dynamic Islet copy could not be removed.');
  ExtractTemporaryFile('old-name.ps1');
  ExtractTemporaryFile('path.ps1');
  if not FileCopy(ExpandConstant('{tmp}\old-name.ps1'), Stage + '\old-name.ps1', False) or
     not FileCopy(ExpandConstant('{tmp}\path.ps1'), Stage + '\path.ps1', False) then
  begin
    ClearStage(Stage);
    RaiseException('Skylight was installed, but the old Dynamic Islet copy could not be removed.');
  end;
  Hook := ExpandConstant('{app}\skylight-hook.exe');
  if not Exec('powershell.exe', '-NoProfile -ExecutionPolicy Bypass -File "' + Stage + '\old-name.ps1" -Hook "' + Hook + '"',
    Stage, SW_SHOWNORMAL, ewWaitUntilTerminated, Code) or (Code <> 0) then
  begin
    ClearStage(Stage);
    RaiseException('Skylight was installed, but the old Dynamic Islet copy could not be removed.');
  end;
  ClearStage(Stage);
end;

procedure SetPath(Add: Boolean);
var
  Old, New, Folder, Part, Rest: String;
  At: Integer;
  There: Boolean;
begin
  Folder := ExpandConstant('{app}');
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', Old) then
    Old := '';
  { Other entries, and variables inside them, stay exactly as they are. }
  Rest := Old;
  New := '';
  There := False;
  while Rest <> '' do
  begin
    At := Pos(';', Rest);
    if At = 0 then
      At := Length(Rest) + 1;
    Part := Copy(Rest, 1, At - 1);
    Delete(Rest, 1, At);
    if CompareText(RemoveBackslash(Part), Folder) = 0 then
      There := True
    else
    begin
      if New <> '' then
        New := New + ';';
      New := New + Part;
    end;
  end;
  if Add and not There then
  begin
    if (Old <> '') and (Copy(Old, Length(Old), 1) <> ';') then
      Old := Old + ';';
    RegWriteExpandStringValue(HKCU, 'Environment', 'Path', Old + Folder);
  end
  else if There and not Add then
    RegWriteExpandStringValue(HKCU, 'Environment', 'Path', New);
end;

procedure CurStepChanged(Step: TSetupStep);
begin
  if Step = ssDone then
    Done := True;
  if Step <> ssPostInstall then
    Exit;
  { From when the app had another name. }
  TakeOldName;
  SetPath(WizardIsTaskSelected('path'));
  { An update from the app is silent and does not say anything about lyrics. }
  if not WizardSilent then
    SetLyrics(WizardIsTaskSelected('lyrics'))
  else if CompareText(ExpandConstant('{param:LYRICS|}'), 'no') = 0 then
    SetLyrics(False);
  { Unticked during an update. }
  if not WizardIsTaskSelected('startup') then
    RegDeleteValue(HKCU, RunKey, '{#App}');
end;

{ An update that went wrong leaves the old version, which was open. }
procedure DeinitializeSetup;
var
  Code: Integer;
begin
  if Open and not Done and WizardSilent and not CheckForMutexes(Running) then
    Exec(ExpandConstant('{app}\skylight.exe'), '', '', SW_SHOWNORMAL, ewNoWait, Code);
end;

function InitializeUninstall: Boolean;
begin
  Result := CloseApp;
  if not Result then
    MsgBox('Skylight is still open. Please quit it with a right-click on the island, then try again.', mbError, MB_OK);
end;

{ The plugin Skylight Control has a helper on some laptops. The app needs it too, if that is installed. }
procedure RemoveHelper;
var
  Code: Integer;
  Helper: String;
begin
  Helper := ExpandConstant('{userappdata}\Skylight\plugins\skylight-control\skylight-control-helper.exe');
  if RegKeyExists(HKLM, 'SYSTEM\CurrentControlSet\Services\SkylightControlHelper') and FileExists(Helper)
    and not FileExists(ExpandConstant('{localappdata}\SkylightControl\skylight-control.exe')) then
    ShellExec('runas', Helper, '--remove', '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if Step = usUninstall then
    RemoveHelper;
  if Step = usPostUninstall then
  begin
    SetPath(False);
    { Also when the app itself switched it on. }
    RegDeleteValue(HKCU, RunKey, '{#App}');
  end;
end;
