[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string]$Exe,
    [switch]$EnLinea,
    [switch]$Ventana
)

$ErrorActionPreference = 'Stop'
$exeReal = (Resolve-Path -LiteralPath $Exe).Path
$temporal = Join-Path ([IO.Path]::GetTempPath()) ('PointPC-Prueba-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $temporal | Out-Null
$portable = Join-Path $temporal 'PointPC.exe'
Copy-Item -LiteralPath $exeReal -Destination $portable

$pe = [IO.File]::ReadAllBytes($portable)
$cabecera = [BitConverter]::ToInt32($pe, 0x3c)
$opcional = $cabecera + 24
if ([BitConverter]::ToUInt16($pe, $cabecera + 4) -ne 0x8664 -or
    [BitConverter]::ToUInt16($pe, $opcional + 0x44) -ne 2 -or
    [BitConverter]::ToUInt32($pe, $opcional + 112 + 14 * 8) -ne 0) {
    throw 'El EXE no es una aplicación de escritorio nativa de Windows x64.'
}
foreach ($codificacion in [Text.Encoding]::ASCII, [Text.Encoding]::Unicode) {
    if ($codificacion.GetString($pe) -match '(?i)PointPC\.Payload\.zip|powershell\.exe|ControladoresListos\.ps1') {
        throw 'El EXE contiene una referencia al motor de scripts anterior.'
    }
}

function Invoke-PointPcTest([string]$Argumentos, [string]$Resultado, [int]$Segundos, [switch]$Visible) {
    $parametros = @{FilePath=$portable; ArgumentList=$Argumentos; WorkingDirectory=$temporal; PassThru=$true}
    if (-not $Visible) { $parametros.WindowStyle = 'Hidden' }
    $proceso = Start-Process @parametros
    if (-not $proceso.WaitForExit($Segundos * 1000)) { throw "La prueba excedió el tiempo límite. PID $($proceso.Id)." }
    if ($proceso.ExitCode -ne 0 -or -not (Test-Path -LiteralPath $Resultado -PathType Leaf)) {
        throw "La prueba falló con código $($proceso.ExitCode)."
    }
}

$inventario = Join-Path $temporal 'Inventario.json'
Invoke-PointPcTest "--prueba-inventario `"$inventario`"" $inventario 40
$datos = Get-Content -LiteralPath $inventario -Raw | ConvertFrom-Json
if (-not $datos.dispositivos.Count) { throw 'La revisión devolvió un inventario vacío.' }
$plan = Join-Path $temporal 'Plan.json'
$modo = if ($EnLinea) { 'en-linea' } else { 'sin-conexion' }
Invoke-PointPcTest "--prueba-plan `"$plan`" $modo" $plan 250
$revision = Get-Content -LiteralPath $plan -Raw | ConvertFrom-Json
if ($Ventana) {
    $archivoVentana = Join-Path $temporal 'Ventana.json'
    Invoke-PointPcTest "--prueba-ventana `"$archivoVentana`"" $archivoVentana 30 -Visible
    $captura = Get-Content -LiteralPath $archivoVentana -Raw | ConvertFrom-Json
    if (-not $captura.captura) { throw 'La ventana no devolvió una captura comprobable.' }
}

[pscustomobject]@{
    Dispositivos = $datos.dispositivos.Count
    Propuestas = $revision[1].propuestas.Count
    PaquetesOEM = $revision[2].paquetes_revisados
    Aviso = ($revision[2].avisos -join ' ')
    SHA256 = (Get-FileHash -LiteralPath $portable -Algorithm SHA256).Hash
    Informe = $temporal
}
