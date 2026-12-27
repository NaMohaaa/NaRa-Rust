; Per-user installer: no admin rights, installs to %LOCALAPPDATA%\Programs\NaRa Rust. It has its own id, folder, startup entry and data,
; so it can be on a PC together with the NaRa written in C# and never touches that one.
; Built by build.ps1 -Installer, which passes AppVersion, SourceDir and OutputDir.
#ifndef AppVersion
  #define AppVersion "2.1.0"
#endif
#define Name "NaRa Rust"
#define Program "NaRa Rust.exe"

[Setup]
AppId={{B7C1F0D4-52A6-4B0E-9E57-6D1A93C4E820}
AppName={#Name}
AppVersion={#AppVersion}
AppVerName={#Name} {#AppVersion}
AppPublisher=NaMoha
AppPublisherURL=https://github.com/NaMohaaa/NaRa-Rust
AppSupportURL=https://github.com/NaMohaaa/NaRa-Rust/issues
AppUpdatesURL=https://github.com/NaMohaaa/NaRa-Rust/releases
VersionInfoVersion={#AppVersion}
VersionInfoCompany=NaMoha
VersionInfoProductName={#Name}
VersionInfoCopyright=(c) 2026 NaMoha
ShowLanguageDialog=no
DefaultDirName={localappdata}\Programs\{#Name}
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19041
OutputDir={#OutputDir}
OutputBaseFilename=NaRa-Rust-Setup-{#AppVersion}
SetupIconFile=..\app\icons\icon.ico
UninstallDisplayIcon={app}\{#Program}
UninstallDisplayName={#Name}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ChangesAssociations=yes
; NaRa is asked to quit below; Restart Manager would only offer to kill it.
CloseApplications=no
; Two of them at once would move each other's files.
SetupMutex=NaRa-Rust-Setup-B7C1F0D4

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"; LicenseFile: "terms.txt"
Name: "ar"; MessagesFile: "compiler:Languages\Arabic.isl"; LicenseFile: "terms.ar.txt"

[CustomMessages]
en.TaskDesktop=Put NaRa on the desktop
ar.TaskDesktop=وضع NaRa على سطح المكتب
en.TaskStartup=Start NaRa when I sign in (it waits in the tray)
ar.TaskStartup=تشغيل NaRa عند تسجيل الدخول (ينتظر بجانب الساعة)
en.LinkComment=All your apps in one place
ar.LinkComment=كل تطبيقاتك في مكان واحد
en.PackFile=NaRa pack
ar.PackFile=حزمة NaRa
en.OpenNow=Open NaRa
ar.OpenNow=فتح NaRa
en.StillRunning=NaRa is still running. Quit it from its icon next to the clock, then try again.
ar.StillRunning=لا يزال NaRa يعمل. أغلقه من أيقونته بجانب الساعة، ثم حاول مرة أخرى.
en.FilesInUse=Another program is using the files of NaRa. Restart your PC, then try again.
ar.FilesInUse=يستخدم برنامج آخر ملفات NaRa. أعد تشغيل الكمبيوتر، ثم حاول مرة أخرى.
en.DeleteData=Delete your NaRa settings, favorites and collections as well?%n%nDesktop shortcuts that NaRa stored stay in Documents either way.
ar.DeleteData=هل تريد أيضًا حذف إعدادات NaRa والمفضلة والمجموعات؟%n%nتبقى اختصارات سطح المكتب التي حفظها NaRa في مجلد المستندات في كل الأحوال.

[Tasks]
Name: "desktopicon"; Description: "{cm:TaskDesktop}"
Name: "startup"; Description: "{cm:TaskStartup}"; Flags: unchecked; Check: IsFirstInstall

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\{#Name}"; Filename: "{app}\{#Program}"; Comment: "{cm:LinkComment}"
Name: "{userdesktop}\{#Name}"; Filename: "{app}\{#Program}"; Comment: "{cm:LinkComment}"; Tasks: desktopicon; Check: WantsDesktopIcon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "{#Name}"; ValueData: """{app}\{#Program}"" --autostart"; Tasks: startup; Flags: uninsdeletevalue
; Files that share a set of apps. Whoever opens them already, such as the NaRa in C#, goes on doing so. ForgetPacks removes all of this.
Root: HKCU; Subkey: "Software\Classes\NaRaRust.Pack"; ValueType: string; ValueData: "{cm:PackFile}"
Root: HKCU; Subkey: "Software\Classes\NaRaRust.Pack\DefaultIcon"; ValueType: string; ValueData: "{app}\{#Program},0"
Root: HKCU; Subkey: "Software\Classes\NaRaRust.Pack\shell\open\command"; ValueType: string; ValueData: """{app}\{#Program}"" ""%1"""
Root: HKCU; Subkey: "Software\Classes\.narapack"; ValueType: string; ValueData: "NaRaRust.Pack"; Flags: createvalueifdoesntexist
Root: HKCU; Subkey: "Software\Classes\.narapack\OpenWithProgids"; ValueType: string; ValueName: "NaRaRust.Pack"; ValueData: ""

[UninstallDelete]
Type: filesandordirs; Name: "{app}\nara-rust-previous"

[Run]
Filename: "{app}\{#Program}"; Description: "{cm:OpenNow}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\{#Program}"; Parameters: "--updated"; Flags: nowait; Check: IsUpdate

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  ApprovedKey = 'Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run';
  PackKey = 'Software\Classes\NaRaRust.Pack';
  PackExtensionKey = 'Software\Classes\.narapack';
  List = 'nara-files.txt';
  Aside = 'nara-rust-previous\';

var
  Folder: String;            { of the program, with a backslash at the end }
  OldFiles: TArrayOfString;
  IsAside, IsStopped, IsDone: Boolean;

{ After that, start-up is switched in the settings of NaRa. An upgrade that remembers the first choice would undo that. }
function IsFirstInstall(): Boolean;
begin
  Result := not RegKeyExists(HKEY_CURRENT_USER, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{B7C1F0D4-52A6-4B0E-9E57-6D1A93C4E820}_is1');
end;

{ NaRa updates itself by running this setup with /SILENT /UPDATE=1. }
function IsUpdate(): Boolean;
begin
  Result := ExpandConstant('{param:UPDATE|0}') = '1';
end;

{ An update must not bring back a shortcut that the user, or "Tidy desktop", took away. }
function WantsDesktopIcon(): Boolean;
begin
  Result := not IsUpdate() or FileExists(ExpandConstant('{userdesktop}\{#Name}.lnk'));
end;

{ The installed version steps aside and comes back if the new one cannot be copied completely (full disk, virus scanner). It lists its
  files itself. Whatever else is in the folder is not ours: people install into folders they already use.
  The list moves last, in both directions. So a list among the files that stepped aside means that the version there is complete, and
  that whatever a setup copied into the folder since is not. }
function MoveOne(Source, Target: String): Boolean;
var
  I: Integer;
begin
  Result := True;
  if not FileExists(Source) then Exit;
  ForceDirectories(ExtractFileDir(Target));
  if FileExists(Target) then DeleteFile(Target);
  Result := RenameFile(Source, Target);
  { A virus scanner that is just reading it lets go again. }
  for I := 1 to 20 do
  begin
    if Result then Exit;
    Sleep(250);
    Result := RenameFile(Source, Target);
  end;
end;

{ Only plain names: the program has no folders of its own. }
function IsOurs(Name: String): Boolean;
begin
  Result := (Name <> '') and (Pos('\', Name) = 0) and (Pos('/', Name) = 0) and (Pos(':', Name) = 0) and (Pos('..', Name) = 0);
end;

function LoadOldFiles(From: String): Boolean;
begin
  Result := LoadStringsFromFile(From, OldFiles);
  if not Result then Exit;
  SetArrayLength(OldFiles, GetArrayLength(OldFiles) + 1);
  OldFiles[GetArrayLength(OldFiles) - 1] := List;
end;

function BringOldVersionBack(): Boolean;
var
  I, Last: Integer;
begin
  Result := True;
  Last := GetArrayLength(OldFiles) - 1;
  for I := 0 to Last do
    if IsOurs(OldFiles[I]) and (Result or (I < Last)) then
      if not MoveOne(Folder + Aside + OldFiles[I], Folder + OldFiles[I]) then Result := False;
  if Result then RemoveDir(Folder + 'nara-rust-previous');
end;

function SetOldVersionAside(): Boolean;
var
  I: Integer;
begin
  Result := True;
  { The last setup never got to its end: a power cut, for example. Without this, half a version would replace the good one. }
  if LoadOldFiles(Folder + Aside + List) then
  begin
    IsAside := True;
    Result := BringOldVersionBack();
    if not Result then Exit;
  end;
  if not LoadOldFiles(Folder + List) then Exit;
  IsAside := True;
  for I := 0 to GetArrayLength(OldFiles) - 1 do
    if Result and IsOurs(OldFiles[I]) then Result := MoveOne(Folder + OldFiles[I], Folder + Aside + OldFiles[I]);
end;

{ From here on the old version is no longer one to come back to, so its list goes first. }
procedure ForgetOldVersion();
var
  I: Integer;
begin
  DeleteFile(Folder + Aside + List);
  for I := 0 to GetArrayLength(OldFiles) - 1 do
    if IsOurs(OldFiles[I]) then DeleteFile(Folder + Aside + OldFiles[I]);
  RemoveDir(Folder + 'nara-rust-previous');
end;

{ A program that runs cannot be opened for writing. Unlike a list of processes, this needs no other program. }
function IsRunning(Exe: String): Boolean;
var
  Stream: TFileStream;
begin
  Result := False;
  if not FileExists(Exe) then Exit;
  try
    Stream := TFileStream.Create(Exe, fmOpenReadWrite or fmShareExclusive);
    Stream.Free;
  except
    Result := True;
  end;
end;

{ Asks it to quit, which saves the settings, and waits up to half a minute for it. }
function StopNaRa(): Boolean;
var
  Code, I: Integer;
  Exe: String;
begin
  Exe := ExpandConstant('{app}\{#Program}');
  if IsRunning(Exe) then Exec(Exe, '--quit', '', SW_HIDE, ewNoWait, Code);
  I := 0;
  while IsRunning(Exe) and (I < 120) do
  begin
    Sleep(250);
    I := I + 1;
  end;
  Result := not IsRunning(Exe);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  Folder := AddBackslash(ExpandConstant('{app}'));
  IsStopped := StopNaRa();
  if not IsStopped then Result := CustomMessage('StillRunning')
  else if not SetOldVersionAside() then
  begin
    { Now, not when the window is closed: whoever follows the advice may never close it. }
    IsAside := not BringOldVersionBack();
    Result := CustomMessage('FilesInUse');
  end;
end;

{ Uninstalling around a running copy would leave half of it behind. }
function InitializeUninstall(): Boolean;
begin
  Result := StopNaRa();
  if not Result then
    SuppressibleMsgBox(CustomMessage('StillRunning'), mbError, MB_OK, IDOK);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep <> ssPostInstall then Exit;
  IsDone := True;
  if IsAside then ForgetOldVersion();
end;

{ Also runs after a failure, when everything that was copied so far is gone again. }
procedure DeinitializeSetup();
var
  Code: Integer;
begin
  if IsDone then Exit;
  if IsAside then BringOldVersionBack();
  { NaRa sees by itself that it is still the old version, and says so. Also when it took too long: by now it may have quit after all. }
  if IsUpdate() and (Folder <> '') and FileExists(Folder + '{#Program}') then
    Exec(Folder + '{#Program}', '--updated', '', SW_SHOWNORMAL, ewNoWait, Code);
end;

{ The folder has its own name, but a name alone is no proof. }
function HasData(Data: String): Boolean;
var
  Marks: Integer;
begin
  Marks := 0;
  if FileExists(Data + '\settings.json') then Marks := Marks + 1;
  if FileExists(Data + '\library.json') then Marks := Marks + 1;
  if FileExists(Data + '\catalog.json') then Marks := Marks + 1;
  if FileExists(Data + '\scan-cache.json') then Marks := Marks + 1;
  Result := Marks >= 2;
end;

{ Pack files, but only what still leads to this copy of NaRa. }
procedure ForgetPacks();
var
  Value: String;
begin
  if not RegQueryStringValue(HKEY_CURRENT_USER, PackKey + '\shell\open\command', '', Value) then Exit;
  if Pos(Lowercase(ExpandConstant('{app}\{#Program}')), Lowercase(Value)) = 0 then Exit;
  RegDeleteKeyIncludingSubkeys(HKEY_CURRENT_USER, PackKey);
  RegDeleteValue(HKEY_CURRENT_USER, PackExtensionKey + '\OpenWithProgids', 'NaRaRust.Pack');
  RegDeleteKeyIfEmpty(HKEY_CURRENT_USER, PackExtensionKey + '\OpenWithProgids');
  if RegQueryStringValue(HKEY_CURRENT_USER, PackExtensionKey, '', Value) and (Value = 'NaRaRust.Pack') then
    RegDeleteValue(HKEY_CURRENT_USER, PackExtensionKey, '');
  RegDeleteKeyIfEmpty(HKEY_CURRENT_USER, PackExtensionKey);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Data: String;
  I: Integer;
begin
  if CurUninstallStep = usUninstall then
  begin
    RegDeleteValue(HKEY_CURRENT_USER, RunKey, '{#Name}');
    { Or a "no" from the Task Manager would still count for the next installation. }
    RegDeleteValue(HKEY_CURRENT_USER, ApprovedKey, '{#Name}');
    ForgetPacks();
  end;
  if CurUninstallStep <> usPostUninstall then Exit;
  Data := ExpandConstant('{localappdata}\{#Name}');
  if not HasData(Data) then Exit;
  { What can be fetched or made again goes in any case. }
  DelTree(Data + '\updates', True, True, True);
  { The browser part of Windows ends a moment after NaRa and holds on to its files until then. }
  for I := 1 to 40 do
  begin
    if DelTree(Data + '\WebView', True, True, True) or not DirExists(Data + '\WebView') then Break;
    Sleep(250);
  end;
  if UninstallSilent() then Exit;
  if MsgBox(CustomMessage('DeleteData'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then DelTree(Data, True, True, True);
end;
