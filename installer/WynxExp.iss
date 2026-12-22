; Optional Inno Setup 6 script if building with ISCC.exe
#define MyAppName "WynxExp"
#define MyAppVersion "1.0.1"
#define MyAppPublisher "Aaryan Maurya (@aaryanmaurya10)"
#define MyAppURL "https://github.com/aaryanmaurya10/WynxExp"
#define MyAppExeName "WynxExp.exe"

[Setup]
AppId={{8C73E49A-4D2B-4E1C-9B24-7F3E2D1A5B80}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={localappdata}\Programs\{#MyAppName}
DefaultGroupName={#MyAppName}
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
LicenseFile=..\docs\TERMS_AND_CONDITIONS.txt
InfoBeforeFile=..\docs\PRIVACY_POLICY.txt
OutputDir=..\dist\WynxExp-{#MyAppVersion}-win64
OutputBaseFilename=WynxExpSetup-v{#MyAppVersion}-win64-Inno
SetupIconFile=..\assets\branding\WynxExp.ico
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\{#MyAppExeName}

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "..\target\release\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\PRIVACY_POLICY.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\TERMS_AND_CONDITIONS.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent
