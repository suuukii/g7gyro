; Instalador do g7gyro. Compile com scripts\build-release.ps1, que informa a versão e a pasta.
#ifndef AppVersion
  #error Use scripts\build-release.ps1
#endif

[Setup]
AppId={{6E0B3C52-7C1D-4B0E-9C55-2F1A7D9E4B71}
AppName=g7gyro
AppVersion={#AppVersion}
AppPublisher=g7gyro
AppPublisherURL=https://github.com/suuukii/g7gyro
AppSupportURL=https://github.com/suuukii/g7gyro/issues
VersionInfoVersion={#AppVersion}
; O serviço só trabalha nesta pasta, que usuários comuns não podem alterar.
DefaultDirName={autopf}\g7gyro
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
LicenseFile={#Stage}\LICENSE-MIT.txt
SetupIconFile=..\assets\g7gyro.ico
UninstallDisplayIcon={app}\g7gyro.exe
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
SetupLogging=yes
CloseApplications=no
OutputBaseFilename=g7gyro-{#AppVersion}-setup

[Languages]
Name: "pt"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Tasks]
Name: "driver"; Description: "Instalar o driver do controle virtual (necessário para os modos Steam, Ports nativos e DualSense)"; GroupDescription: "Baixa o libvirtualgamepad do GitHub e adiciona ao Windows um certificado criado neste PC. Jogos com anti-cheat podem não aceitar controles virtuais:"; Flags: unchecked; Check: not HasDriver

[Files]
Source: "{#Stage}\*"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{commonprograms}\g7gyro"; Filename: "{app}\g7gyro.exe"

[Run]
Filename: "{app}\g7gyro.exe"; Description: "Abrir o g7gyro"; Flags: postinstall nowait runasoriginaluser skipifsilent

[UninstallDelete]
Type: files; Name: "{app}\g7gyro.log"
Type: files; Name: "{app}\last-session.json"
Type: files; Name: "{app}\config.tmp"

[Code]
const
  WM_CLOSE = $0010;

function HasDriver: Boolean;
begin
  Result := DirExists(ExpandConstant('{commonpf64}\g7gyro-driver'));
end;

{ O ícone desliga o g7gyro e fecha a janela antes de sair. }
function CloseProgram: Boolean;
var
  Window: HWND;
  Tries: Integer;
begin
  for Tries := 1 to 40 do begin
    Window := FindWindowByClassName('g7gyro-tray');
    if Window = 0 then
      break;
    if Tries = 1 then
      PostMessage(Window, WM_CLOSE, 0, 0);
    Sleep(250);
  end;
  Result := Window = 0;
  if Result then
    Sleep(1500);
end;

function Run(const Name, Parameters: String; Show: Integer): Boolean;
var
  Code: Integer;
begin
  Result := Exec(Name, Parameters, '', Show, ewWaitUntilTerminated, Code) and (Code = 0);
  Log(Format('%s %s: ok=%d code=%d', [Name, Parameters, Ord(Result), Code]));
end;

function Driver(const Action: String): Boolean;
begin
  Result := Run(ExpandConstant('{sysnative}\WindowsPowerShell\v1.0\powershell.exe'),
    '-NoProfile -ExecutionPolicy Bypass -File "' + ExpandConstant('{app}\virtual-pad-driver.ps1') +
    '" -Action ' + Action, SW_SHOWNORMAL);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if not CloseProgram then
    Result := 'Feche o g7gyro pelo ícone perto do relógio e tente de novo.'
  else
    { Falha quando o serviço não existe ou já está parado, o que não é problema. }
    Run(ExpandConstant('{sysnative}\net.exe'), 'stop g7gyro', SW_HIDE);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep <> ssPostInstall then
    exit;
  if not Run(ExpandConstant('{app}\g7gyro-svc.exe'), '--install', SW_HIDE) then
    SuppressibleMsgBox('O serviço do g7gyro não pôde ser registrado. Reinicie o PC e instale de novo.',
      mbError, MB_OK, IDOK);
  if WizardIsTaskSelected('driver') then
    if not Driver('Install') then
      SuppressibleMsgBox('O driver do controle virtual não foi instalado. O modo Emuladores funciona sem ele. ' +
        'Para tentar de novo, execute este instalador outra vez.', mbError, MB_OK, IDOK);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep <> usUninstall then
    exit;
  CloseProgram;
  if HasDriver then
    if SuppressibleMsgBox('Remover também o driver do controle virtual e o certificado dele?',
      mbConfirmation, MB_YESNO, IDNO) = IDYES then
      if not Driver('Remove') then
        SuppressibleMsgBox('O driver não pôde ser removido por completo.', mbError, MB_OK, IDOK);
  { Também devolve o G7 aos jogos. }
  if not Run(ExpandConstant('{app}\g7gyro-svc.exe'), '--uninstall', SW_HIDE) then
    SuppressibleMsgBox('O serviço do g7gyro não pôde ser removido.', mbError, MB_OK, IDOK);
end;
