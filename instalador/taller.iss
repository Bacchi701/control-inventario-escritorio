; Instalador de Taller. Compilar: instalador\crear.ps1
; Se instala solo para quien lo abre, sin permisos de administrador.

#define Programa "..\target\release\taller.exe"
#define Version GetVersionNumbersString(Programa)

[Setup]
AppId={{8C0B6B0E-3C0B-4B52-9E0A-6A3B7E1D5F42}
AppName=Taller
AppVersion={#Version}
AppVerName=Taller
VersionInfoVersion={#Version}
DefaultDirName={localappdata}\Programs\Taller
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\entrega
OutputBaseFilename=Instalar Taller
SetupIconFile=..\crates\ventana\recursos\taller.ico
UninstallDisplayIcon={app}\Taller.exe
UninstallDisplayName=Taller
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
; Al actualizar con la app abierta, ofrece cerrarla.
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "escritorio"; Description: "Poner un acceso directo en el escritorio"

[Files]
Source: "{#Programa}"; DestDir: "{app}"; DestName: "Taller.exe"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Taller"; Filename: "{app}\Taller.exe"
Name: "{autodesktop}\Taller"; Filename: "{app}\Taller.exe"; Tasks: escritorio

[Run]
Filename: "{app}\Taller.exe"; Description: "Abrir Taller"; Flags: nowait postinstall skipifsilent

[Code]
{ Los datos están en otra carpeta (AppData\Local\Taller) y nunca se borran. }
function InitializeUninstall(): Boolean;
var
  Archivo: TFileStream;
begin
  Result := True;
  try
    { Windows no deja escribir en un programa que está abierto. }
    Archivo := TFileStream.Create(ExpandConstant('{app}\Taller.exe'), fmOpenReadWrite);
    Archivo.Free;
  except
    if FileExists(ExpandConstant('{app}\Taller.exe')) then
    begin
      SuppressibleMsgBox('Taller está abierto. Ciérralo y vuelve a intentarlo.', mbInformation, MB_OK, IDOK);
      Result := False;
    end;
  end;
end;

procedure CurUninstallStepChanged(Paso: TUninstallStep);
begin
  if Paso = usPostUninstall then
    SuppressibleMsgBox('Taller se quitó de este computador. Tus datos y copias siguen guardados: si lo instalas otra vez, aparecerán como estaban.', mbInformation, MB_OK, IDOK);
end;
