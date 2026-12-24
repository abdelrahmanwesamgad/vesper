; The installer for Windows: for this user only, so it needs no administrator and Vesper can update itself.
[Setup]
AppId={{6E0C3C5B-6C0B-4B39-9C1D-3B0C6B1B7A55}
AppName=Vesper
AppVersion={#Version}
AppPublisher=abdelrahmanwesamgad
AppPublisherURL=https://github.com/abdelrahmanwesamgad/vesper
DefaultDirName={localappdata}\Programs\Vesper
PrivilegesRequired=lowest
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
MinVersion=10.0.17763
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=no
ChangesEnvironment=yes
SourceDir=..
OutputDir={#Out}
OutputBaseFilename=Vesper-Setup
SetupIconFile=vesper.ico
UninstallDisplayIcon={app}\Vesper.exe
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
#if FileExists(CompilerPath + "Languages\Arabic.isl")
Name: "ar"; MessagesFile: "compiler:Languages\Arabic.isl"
#endif

[Files]
Source: "target\release\vesper.exe"; DestDir: "{app}"; DestName: "Vesper.exe"; Flags: ignoreversion
; `vesper` in cmd and PowerShell: a .com is found before an .exe of the same name
Source: "target\release\vesper-console.exe"; DestDir: "{app}"; DestName: "vesper.com"; Flags: ignoreversion
Source: "{#Out}\LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Vesper"; Filename: "{app}\Vesper.exe"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Vesper"; Flags: uninsdeletevalue dontcreatekey

[Run]
Filename: "{app}\Vesper.exe"; Description: "{cm:LaunchProgram,Vesper}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: files; Name: "{app}\Vesper.*.exe"
Type: filesandordirs; Name: "{localappdata}\Vesper\models"

[Code]
procedure CloseVesper;
var Code: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/f /im Vesper.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  CloseVesper;
  Result := '';
end;

{ The folder in this user's PATH, once; the rest of the PATH stays as it is. }
procedure UserPath(Add: Boolean);
var Path, Dir: String; P: Integer;
begin
  Path := '';
  if RegValueExists(HKCU, 'Environment', 'Path') and not RegQueryStringValue(HKCU, 'Environment', 'Path', Path) then exit;
  Dir := ExpandConstant('{app}');
  { between semicolons, so that only a whole entry is found }
  P := Pos(';' + Lowercase(Dir) + ';', ';' + Lowercase(Path) + ';');
  if Add then begin
    if P > 0 then exit;
    if (Path <> '') and (Path[Length(Path)] <> ';') then Path := Path + ';';
    Path := Path + Dir;
  end else begin
    if P = 0 then exit;
    if P > 1 then P := P - 1; { with the semicolon before it }
    Delete(Path, P, Length(Dir) + 1);
  end;
  RegWriteExpandStringValue(HKCU, 'Environment', 'Path', Path);
end;

procedure CurStepChanged(Step: TSetupStep);
begin
  if Step = ssPostInstall then UserPath(True);
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if Step = usUninstall then begin
    CloseVesper;
    UserPath(False);
  end;
end;
