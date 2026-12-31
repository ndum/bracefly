; The installer for Windows, for Inno Setup 7.
; scripts\make-installer.ps1 builds the program and compiles this file; it passes
; Version, Program, WindowProgram and Output.
;
; It installs for the current user and needs no administrator: the program goes into
; %LOCALAPPDATA%\Programs\Bracefly. Open With and PATH are registered and
; unregistered by the program itself. The settings, the session and the local history
; stay when the program is uninstalled.

#ifndef Version
  #error Version is missing. Use scripts\make-installer.ps1.
#endif
#ifndef Program
  #error Program is missing. Use scripts\make-installer.ps1.
#endif
#ifndef WindowProgram
  #error WindowProgram is missing. Use scripts\make-installer.ps1.
#endif
#ifndef Output
  #define Output "..\target\installer"
#endif

[Setup]
; Never change this: Windows recognizes the installed program by it.
AppId={{7A7C4B81-A320-4D3E-8760-FCADD1AD8FAB}
AppName=Bracefly
AppVersion={#Version}
AppVerName=Bracefly {#Version}
AppPublisher=The authors of Bracefly
AppCopyright=Copyright (c) 2026 The authors of Bracefly
VersionInfoVersion={#Version}
VersionInfoDescription=Bracefly Setup
SetupArchitecture=x64
ArchitecturesAllowed=x64compatible
; Windows 10 22H2
MinVersion=10.0.19045
PrivilegesRequired=lowest
DefaultDirName={userpf}\Bracefly
; The folder can be there already, with a program that somebody built.
DirExistsWarning=no
DisableProgramGroupPage=yes
WizardStyle=modern dynamic
WizardImageFile=..\assets\icon\installer\side.png
WizardSmallImageFile=..\assets\icon\installer\corner-*.png
SetupIconFile=..\assets\icon\bracefly.ico
UninstallDisplayIcon={app}\bracefly.exe
UninstallDisplayName=Bracefly
OutputDir={#Output}
OutputBaseFilename=Bracefly-{#Version}-x64-Setup
Compression=lzma2/ultra64
SolidCompression=yes
; A running editor saves its session when it is asked to close.
CloseApplications=yes
RestartApplications=no
; The language is that of Windows. Setup asks only when that is another one.
ShowLanguageDialog=auto

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "german"; MessagesFile: "compiler:Languages\German.isl"

[Messages]
english.FinishedHeadingLabel=Bracefly has been installed
german.FinishedHeadingLabel=Bracefly wurde installiert
english.FinishedLabel=It is available in the Start menu.
german.FinishedLabel=Es steht im Startmenü.

[CustomMessages]
; The words of the same command in the editor.
english.RegisterTask=Register Bracefly for Open With and PATH
german.RegisterTask=Bracefly für Öffnen mit und PATH registrieren

[Tasks]
Name: "register"; Description: "{cm:RegisterTask}"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
; From Windows 11 24H2 on a console program can say that it wants no console of its own.
; Before that it gets the copy that is marked as a program with a window.
Source: "{#Program}"; DestDir: "{app}"; DestName: "bracefly.exe"; Flags: ignoreversion; MinVersion: 10.0.26100
Source: "{#WindowProgram}"; DestDir: "{app}"; DestName: "bracefly.exe"; Flags: ignoreversion; OnlyBelowVersion: 10.0.26100

[Icons]
Name: "{userprograms}\Bracefly"; Filename: "{app}\bracefly.exe"; Check: KeepsShortcut(ExpandConstant('{userprograms}\Bracefly.lnk'))
Name: "{userdesktop}\Bracefly"; Filename: "{app}\bracefly.exe"; Tasks: desktopicon; Check: KeepsShortcut(ExpandConstant('{userdesktop}\Bracefly.lnk'))

[Run]
Filename: "{app}\bracefly.exe"; Parameters: "--register"; Flags: runhidden; Tasks: register; Check: KeepsRegistration
Filename: "{app}\bracefly.exe"; Description: "{cm:LaunchProgram,Bracefly}"; Flags: nowait postinstall skipifsilent
; The same after an update by the editor itself, when it is to run again.
Filename: "{app}\bracefly.exe"; Flags: nowait; Check: StartsAgain

[UninstallRun]
Filename: "{app}\bracefly.exe"; Parameters: "--unregister"; Flags: runhidden; RunOnceId: "Unregister"

[UninstallDelete]
; An update that was downloaded and not installed.
Type: filesandordirs; Name: "{localappdata}\Bracefly\update"
; Setup removes only a folder that it made itself.
Type: dirifempty; Name: "{app}"

[Code]
var
  WasOpen, IsUpdate: Boolean;

// The editor updates itself with this installer once it has ended, without a window of
// the installer.
function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  // Setup closes a running editor after this.
  WasOpen := FindWindowByClassName('Bracefly') <> 0;
  IsUpdate := WizardSilent and FileExists(ExpandConstant('{app}\bracefly.exe'));
  Result := '';
end;

// An update asks nothing, so it does not bring back what the user has removed since the
// installation: a shortcut, or the registration, which a command of the editor removes.
function KeepsShortcut(Path: String): Boolean;
begin
  Result := not IsUpdate or FileExists(Path);
end;

function KeepsRegistration: Boolean;
begin
  Result := not IsUpdate or
    RegKeyExists(HKEY_CURRENT_USER, 'Software\Classes\Applications\bracefly.exe');
end;

// The editor passes /STARTAGAIN=1 when the user wants to go on, and whoever opened it again
// in the meantime is to find it open.
function StartsAgain: Boolean;
begin
  Result := WizardSilent and
    (WasOpen or (ExpandConstant('{param:STARTAGAIN|0}') = '1'));
end;

// Windows lets nobody write to a program that runs, and nobody remove it.
function IsRunning: Boolean;
var
  Path: String;
begin
  Path := ExpandConstant('{app}\bracefly.exe');
  Result := False;
  if FileExists(Path) then
    try
      TFileStream.Create(Path, fmOpenReadWrite).Free;
    except
      Result := True;
    end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usAppMutexCheck then
    while IsRunning do
      if SuppressibleMsgBox(FmtMessage(SetupMessage(msgUninstallAppRunningError), ['Bracefly']),
        mbError, MB_OKCANCEL, IDCANCEL) <> IDOK then
        Abort;
end;
