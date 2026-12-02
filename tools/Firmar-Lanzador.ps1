param(
    [Parameter(Mandatory)][string]$Path,
    [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{40}$')][string]$Thumbprint,
    [Parameter(Mandatory)][string]$SignTool,
    [string]$TimestampUrl = 'http://timestamp.digicert.com'
)

$ErrorActionPreference = 'Stop'
$exe = (Get-Item -LiteralPath $Path).FullName
if ((Split-Path -Leaf $exe) -ne 'PointPC.exe') { throw 'Elige el PointPC.exe compilado para la publicación.' }
$cert = Get-Item -LiteralPath "Cert:\CurrentUser\My\$Thumbprint"
if (-not $cert.HasPrivateKey -or $cert.EnhancedKeyUsageList.ObjectId -notcontains '1.3.6.1.5.5.7.3.3') {
    throw 'El certificado seleccionado debe tener acceso a la clave de firma de código.'
}
& $SignTool sign /sha1 $Thumbprint /fd SHA256 /tr $TimestampUrl /td SHA256 $exe
if ($LASTEXITCODE -ne 0) { throw 'SignTool no pudo firmar y sellar el ejecutable.' }
& $SignTool verify /pa /all /tw /v $exe
if ($LASTEXITCODE -ne 0) { throw 'Windows no verificó la firma y su sello de tiempo.' }
$signature = Get-AuthenticodeSignature -LiteralPath $exe
if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Thumbprint -ne $Thumbprint -or -not $signature.TimeStamperCertificate) {
    throw 'No se pudo confirmar el editor esperado o su sello de tiempo.'
}
$signature
