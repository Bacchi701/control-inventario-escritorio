# Compila el programa y crea entrega\Instalar Taller.exe. Necesita Inno Setup 6.
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)
cargo build --release -p ventana --bin taller
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$iscc = @("$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe") |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'No se encuentra Inno Setup 6.' }
& $iscc /Qp instalador\taller.iss
exit $LASTEXITCODE
