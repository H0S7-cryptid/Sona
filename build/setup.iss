[Setup]
AppId=Sona.Dictation
AppName=Sona
AppVersion={#SonaVersion}
AppMutex=Local\Sona.Dictation.Running
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\Sona
DefaultGroupName=Sona
DisableProgramGroupPage=yes
DisableDirPage=yes
UninstallDisplayIcon={app}\Sona.exe
SetupIconFile=..\assets\sona.ico
WizardStyle=modern dynamic
Compression=lzma2/fast
SolidCompression=yes
OutputDir=..\dist\installer
OutputBaseFilename=Sona-Setup-x64

[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"

[Files]
Source: "{#SonaExe}"; DestDir: "{app}"; DestName: "Sona.exe"; Flags: ignoreversion
Source: "{#OrtDir}\lib\onnxruntime.dll"; DestDir: "{app}\runtime"; Flags: ignoreversion
Source: "{#OrtDir}\lib\onnxruntime_providers_shared.dll"; DestDir: "{app}\runtime"; Flags: ignoreversion
Source: "{#CrtDir}\msvcp140.dll"; DestDir: "{app}\runtime"; Flags: ignoreversion
Source: "{#CrtDir}\msvcp140_1.dll"; DestDir: "{app}\runtime"; Flags: ignoreversion
Source: "{#CrtDir}\vcruntime140.dll"; DestDir: "{app}\runtime"; Flags: ignoreversion
Source: "{#CrtDir}\vcruntime140_1.dll"; DestDir: "{app}\runtime"; Flags: ignoreversion
Source: "..\licenses\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#OrtDir}\LICENSE"; DestDir: "{app}\runtime"; Flags: ignoreversion
Source: "{#OrtDir}\ThirdPartyNotices.txt"; DestDir: "{app}\runtime"; Flags: ignoreversion
Source: "{#OrtDir}\Privacy.md"; DestDir: "{app}\runtime"; Flags: ignoreversion

[Icons]
Name: "{group}\Sona"; Filename: "{app}\Sona.exe"; WorkingDir: "{app}"

[Run]
Filename: "{app}\Sona.exe"; Description: "{cm:LaunchProgram,Sona}"; Flags: postinstall nowait skipifsilent

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Command: String;
begin
  if (Step = usPostUninstall) and RegQueryStringValue(HKCU, RunKey, 'Sona', Command) then
    if CompareText(Command, ExpandConstant('"{app}\Sona.exe" --startup')) = 0 then
      RegDeleteValue(HKCU, RunKey, 'Sona');
end;
