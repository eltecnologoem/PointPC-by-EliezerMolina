[CmdletBinding()]
param(
    [string]$Destino = (Join-Path $PSScriptRoot '..\release'),
    [string]$Cargo = 'cargo.exe'
)

$ErrorActionPreference = 'Stop'
$nativo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\native')).Path
Push-Location -LiteralPath $nativo
try {
    & $Cargo build --release --locked --target x86_64-pc-windows-msvc
    if ($LASTEXITCODE) { throw "Cargo terminó con el código $LASTEXITCODE." }
    if (-not (Test-Path -LiteralPath $Destino -PathType Container)) {
        New-Item -ItemType Directory -Path $Destino | Out-Null
    }
    Copy-Item -LiteralPath (Join-Path $nativo 'target\x86_64-pc-windows-msvc\release\PointPC.exe') -Destination $Destino
} finally {
    Pop-Location
}
