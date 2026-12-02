[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string]$Exe,
    [string]$Destino
)

$ErrorActionPreference = 'Stop'
$raiz = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$origen = Get-Item -LiteralPath $Exe
$version = $origen.VersionInfo.ProductVersion
if ($origen.VersionInfo.OriginalFilename -ne 'PointPC.exe' -or $version -notmatch '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*))?$') {
    throw 'El ejecutable debe ser una compilación estable de PointPC.'
}
if (-not $Destino) { $Destino = Join-Path $raiz "release\v$version" }
if (-not (Test-Path -LiteralPath $Destino)) { New-Item -ItemType Directory -Path $Destino | Out-Null }
$destinoReal = (Resolve-Path -LiteralPath $Destino).Path
$portable = Join-Path $destinoReal 'PointPC.exe'
$zip = Join-Path $destinoReal 'PointPC-portable.zip'
$huellas = Join-Path $destinoReal 'PointPC-SHA256.txt'
foreach ($archivo in $zip,$huellas) {
    if (Test-Path -LiteralPath $archivo) { throw "Usa una carpeta de salida nueva o archiva la versión existente. Ya existe $archivo." }
}
if ($origen.FullName -ne $portable) { Copy-Item -LiteralPath $origen.FullName -Destination $portable }
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archivos = [ordered]@{
    'PointPC.exe' = $portable
    'README.md' = (Join-Path $raiz 'docs\PORTABLE.md')
    'RELEASE_NOTES.md' = (Join-Path $raiz 'RELEASE_NOTES.md')
    'LICENCIAS-TERCEROS.txt' = (Join-Path $raiz 'docs\LICENCIAS-TERCEROS.txt')
}
$archive = [IO.Compression.ZipFile]::Open($zip, [IO.Compression.ZipArchiveMode]::Create)
try {
    foreach ($entrada in $archivos.GetEnumerator()) {
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $entrada.Value, $entrada.Key,
            [IO.Compression.CompressionLevel]::Optimal)
    }
} finally {
    $archive.Dispose()
}

$sumas = foreach ($archivo in $zip,$portable) {
    $hash = (Get-FileHash -LiteralPath $archivo -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $(Split-Path -Leaf $archivo)"
}
$sumas | Set-Content -LiteralPath $huellas -Encoding ascii
