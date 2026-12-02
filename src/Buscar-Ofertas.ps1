param([Parameter(Mandatory)][string]$ResultPath,[string]$CatalogInput)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'Motor.ps1')

$report = try {
    $warning = $null
    if ($CatalogInput) {
        $request = Get-Content -LiteralPath $CatalogInput -Encoding UTF8 -Raw | ConvertFrom-Json
        $offers = @(Find-CatalogDriverOffers $request.Devices $request.Build $request.Architecture -WarningVariable catalogWarnings)
        if ($catalogWarnings) { $warning = [string]$catalogWarnings[0] }
    } else {
        $session = New-Object -ComObject Microsoft.Update.Session
        $session.ClientApplicationID = 'PointPC by EliezerMolina'
        $offers = @(Get-MicrosoftOffers $session | ForEach-Object { ConvertTo-Offer $_ })
    }
    [pscustomobject]@{ Offers=$offers; Warning=$warning }
} catch {
    [pscustomobject]@{ Offers=@(); Warning=$_.Exception.Message }
}

$report | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $ResultPath -Encoding UTF8
