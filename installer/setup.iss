; ASUS TUF Fan Control — Inno Setup 6 Installer Script
; Invoked automatically by build.ps1 with /DMyAppVersion=<version> /DMyOutDir=<dir>

#ifndef MyAppVersion
  #define MyAppVersion "0.2.3"
#endif
#ifndef MyOutDir
  #define MyOutDir "..\.."
#endif

#define MyAppName "ASUS TUF Fan Control"
#define MyAppPublisher "Albresky"
#define MyAppURL "https://github.com/Albresky/ASUS-Rust-FanControl"
#define MyAppExeName "asus-rust-fancontrol.exe"

[Setup]
AppId={{7E8B42D1-6C5A-4B0F-9D21-A5E4B2F90C11}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} v{#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}/issues
AppUpdatesURL={#MyAppURL}/releases
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\assets\fan.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
OutputDir={#MyOutDir}
OutputBaseFilename=ASUS-TUF-Fan-Control-v{#MyAppVersion}-setup-x86_64
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "autostart"; Description: "开机自动启动（通过任务计划程序免 UAC）/ Auto-start at Windows logon"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\target\release\asus-rust-fancontrol.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\CHANGELOG.zh-CN.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\CHANGELOG.en-US.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
Filename: "schtasks.exe"; Parameters: "/Create /F /TN ""TufFanControl_AutoStart"" /TR ""\""{app}\{#MyAppExeName}\"""" /SC ONLOGON /RL HIGHEST"; Flags: runhidden; Tasks: autostart
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent runascurrentuser shellexec
Filename: "{app}\{#MyAppExeName}"; Flags: nowait skipifnotsilent runascurrentuser shellexec

[UninstallRun]
Filename: "taskkill.exe"; Parameters: "/F /IM {#MyAppExeName}"; Flags: runhidden; RunOnceId: "KillApp"
Filename: "schtasks.exe"; Parameters: "/Delete /F /TN ""TufFanControl_AutoStart"""; Flags: runhidden; RunOnceId: "DelAutoStart"

[UninstallDelete]
Type: filesandordirs; Name: "{commonappdata}\ASUS-TUF-Fan-Control\staged_update"

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  { Ensure any elevated SYSTEM instance is cleanly terminated before replacing binary }
  Exec('taskkill.exe', '/F /IM asus-rust-fancontrol.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Sleep(250);
  Result := '';
end;
