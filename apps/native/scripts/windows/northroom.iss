; Northroom's Windows setup (Inno Setup 6). scripts/package-windows.sh compiles it and defines
; AppVersion, AppIdentifier, Source (the app folder), Icon, OutputDir and OutputName.
;
; Installs per user into %LOCALAPPDATA%\Programs\Northroom with no administrator rights. Each
; identifier has one AppId, so the same setup updates in place. The updater runs it silently
; (gpui/shell/src/updates.rs):
;   /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /NOCLOSEAPPLICATIONS /DIR=<install folder>
;   /WAITPID=<app> [/RELAUNCH=1]
; It waits for the app to exit and for others to be done with its files, installs, and opens the new
; app when /RELAUNCH=1. A person who runs the setup is asked about what it would close; an update
; asks nobody, so it closes nothing (it ended a program that had only looked at the app's files).
;
; An app started while its files are replaced would be of two versions at once, and hold on to what
; is still to be replaced. For as long as this works it holds an event the app looks for before
; anything else: that start sets it and ends, and the app is opened once this is done
; (core/src/second_start.rs).
;
; Windows replaces no program that runs. The sessions' keepers and their agents' bridges run from
; copies of their own (core/src/sessions/kept.rs) and run on through an update. A host with no
; window, which serves a computer that stays reachable once the app is closed, is told to stop
; first and started again after, made or not (core/src/remote/stay/windows.rs).

#if AppIdentifier == "com.northroom.app"
  #define AppId "{{692C3AC0-7C0B-4408-A77B-3A9D1A1AEEFE}"
  #define AppTitle "Northroom"
#else
  #define AppId "{{B6C82DF6-ABB0-4235-BB85-7BE58922FA3E}"
  #define AppTitle "Northroom Dev"
#endif

[Setup]
AppId={#AppId}
AppName={#AppTitle}
AppVersion={#AppVersion}
AppVerName={#AppTitle} {#AppVersion}
AppPublisher=Northroom
AppPublisherURL=https://northroom.com
VersionInfoVersion={#AppVersion}
DefaultDirName={autopf}\{#AppTitle}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
; Windows 10 1809 and later: WebView2 and ConPTY.
MinVersion=10.0.17763
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#OutputDir}
OutputBaseFilename={#OutputName}
SetupIconFile={#Icon}
UninstallDisplayIcon={app}\Northroom.exe
UninstallDisplayName={#AppTitle}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[InstallDelete]
; Replace Resources whole so files dropped from a release don't linger.
Type: filesandordirs; Name: "{app}\Resources"

[Files]
Source: "{#Source}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\{#AppTitle}"; Filename: "{app}\Northroom.exe"
Name: "{autodesktop}\{#AppTitle}"; Filename: "{app}\Northroom.exe"; Tasks: desktopicon

[Run]
; An app that opens next starts it itself, and would wait for one that was just begun.
Filename: "{app}\northroom-host.exe"; Parameters: "stay"; Flags: nowait; Check: StaysReachable and not Relaunching
Filename: "{app}\Northroom.exe"; Flags: nowait; Check: Relaunching
Filename: "{app}\Northroom.exe"; Description: "{cm:LaunchProgram,{#AppTitle}}"; Flags: nowait postinstall skipifsilent

[Code]
const
  SYNCHRONIZE = $00100000;
  WAIT_SECONDS = 60;

var
  Installed: Boolean;
  { The host with no window, once it was told to stop. }
  Stopped: String;
  { The event an app that is started meanwhile sets, while this holds it; the folder it is for; and
    whether one did. }
  Replacing: Cardinal;
  Held: String;
  Asked: Boolean;

function OpenProcess(Access: Cardinal; Inherit: Integer; Id: Cardinal): Cardinal;
  external 'OpenProcess@kernel32.dll stdcall';
function WaitForSingleObject(Handle: Cardinal; Milliseconds: Cardinal): Cardinal;
  external 'WaitForSingleObject@kernel32.dll stdcall';
function CloseHandle(Handle: Cardinal): Integer;
  external 'CloseHandle@kernel32.dll stdcall';
function CreateEvent(Security, StaysSet, IsSet: Integer; Name: String): Cardinal;
  external 'CreateEventW@kernel32.dll stdcall';

{ From here on an app started in this folder ends at once, and is opened when this is done. }
procedure HoldStarts(Folder: String);
var
  Name: String;
begin
  if Replacing <> 0 then
    Exit;
  Held := RemoveBackslashUnlessRoot(Folder);
  Name := Lowercase(Held);
  StringChangeEx(Name, '\', '/', True);
  Replacing := CreateEvent(0, 1, 0, 'Local\northroom-setup-' + Name);
end;

{ The app can be started again, as the last thing before this starts it itself. }
procedure LetStarts();
begin
  if Replacing = 0 then
    Exit;
  Asked := WaitForSingleObject(Replacing, 0) = 0;
  CloseHandle(Replacing);
  Replacing := 0;
end;

{ Waits for the app that started the update to exit, so its files can be replaced. }
function InitializeSetup(): Boolean;
var
  Id: Cardinal;
  Handle: Cardinal;
begin
  Id := StrToIntDef(ExpandConstant('{param:WAITPID|0}'), 0);
  if Id <> 0 then
  begin
    if ExpandConstant('{param:DIR|}') <> '' then
      HoldStarts(ExpandConstant('{param:DIR|}'));
    Handle := OpenProcess(SYNCHRONIZE, 0, Id);
    if Handle <> 0 then
    begin
      WaitForSingleObject(Handle, WAIT_SECONDS * 1000);
      CloseHandle(Handle);
    end;
  end;
  Result := True;
end;

{ Tells the host with no window to stop, and waits until it has. }
procedure StopHost();
var
  Code: Integer;
  Host: String;
begin
  Host := ExpandConstant('{app}\northroom-host.exe');
  if FileExists(Host) then
  begin
    Exec(Host, 'stop', '', SW_HIDE, ewWaitUntilTerminated, Code);
    Stopped := Host;
  end;
end;

function IsFree(Name: String): Boolean;
var
  Opened: TFileStream;
begin
  Result := True;
  try
    Opened := TFileStream.Create(Name, fmOpenReadWrite or fmShareExclusive);
    Opened.Free;
  except
    Result := False;
  end;
end;

{ Whether nobody has one of the files in this folder open, which can't be replaced then. }
function AreFree(Folder: String): Boolean;
var
  Found: TFindRec;
  Name: String;
begin
  Result := True;
  if FindFirst(Folder + '\*', Found) then
  try
    repeat
      Name := Folder + '\' + Found.Name;
      if Found.Attributes and FILE_ATTRIBUTE_DIRECTORY = 0 then
        Result := IsFree(Name)
      else if (Found.Name <> '.') and (Found.Name <> '..') then
        Result := AreFree(Name);
    until not Result or not FindNext(Found);
  finally
    FindClose(Found);
  end;
end;

{ Nothing is changed yet here. In an update, others are waited for: one that gave up halfway would
  leave the app in pieces. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Left: Integer;
begin
  StopHost();
  Result := '';
  if not WizardSilent() then
    Exit;
  Left := WAIT_SECONDS * 4;
  while not AreFree(ExpandConstant('{app}')) do
  begin
    if Left = 0 then
    begin
      Result := 'Another program has Northroom''s files open.';
      Exit;
    end;
    Left := Left - 1;
    Sleep(250);
  end;
end;

{ Whether the person has this computer stay reachable while the app is closed, and has not switched
  that off in Windows' own settings: the first byte kept there is odd then. }
function StaysReachable(): Boolean;
var
  Kept: AnsiString;
begin
  Result := RegValueExists(HKEY_CURRENT_USER,
    'Software\Microsoft\Windows\CurrentVersion\Run', 'Northroom');
  if RegQueryBinaryValue(HKEY_CURRENT_USER,
    'Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run', 'Northroom', Kept) then
    if (Length(Kept) > 0) and (Ord(Kept[1]) mod 2 = 1) then
      Result := False;
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if Step = usUninstall then
  begin
    StopHost();
    RegDeleteValue(HKEY_CURRENT_USER, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Northroom');
  end;
end;

{ Whether this opens the app when it is done: the update was to, or it was started meanwhile. }
function Relaunching(): Boolean;
begin
  LetStarts();
  Result := Asked or (ExpandConstant('{param:RELAUNCH|0}') = '1');
end;

procedure CurStepChanged(Step: TSetupStep);
begin
  if Step = ssInstall then
    HoldStarts(ExpandConstant('{app}'));
  if Step = ssPostInstall then
    Installed := True;
end;

{ A setup that changed nothing leaves what it found running: an update opens the app again, and the
  host that keeps this computer reachable is started again. }
procedure DeinitializeSetup();
var
  Code: Integer;
begin
  if Installed then
    Exit;
  if Relaunching() then
    Exec(AddBackslash(Held) + 'Northroom.exe', '', '', SW_SHOWNORMAL, ewNoWait, Code)
  else if (Stopped <> '') and StaysReachable() then
    Exec(Stopped, 'stay', '', SW_HIDE, ewNoWait, Code);
end;
