function Get-AsusChipsetOffer($device, $build, $architecture, $board) {
    if ($board -ne 'TUF GAMING Z690-PLUS WIFI D4' -or $architecture -ne 'AMD64' -or $build -lt 19041) { return }
    $ids = @('PCI\VEN_8086&DEV_7AA3','PCI\VEN_8086&DEV_7AA4')
    if (-not @($device.Ids | Where-Object { $_ -match '^PCI\\VEN_8086&DEV_7AA[34]&SUBSYS_86941043(?:$|&REV_[0-9A-F]{2}$)' }).Count) { return }
    [pscustomobject]@{
        Key='asus-z690-d4-chipset-101377'; Kind='ASUSZIP'; Source='ASUS'
        Title='Intel Chipset para ASUS TUF GAMING Z690-PLUS WIFI D4'
        Version='10.1.37.7'; VersionPackage='10.1.20314.8688'; Ids=$ids
        Page='https://www.asus.com/uk/supportonly/tuf%20gaming%20z690-plus%20wifi%20d4/helpdesk_download/'
        File='DRV_Chipset_Intel_ARL_TP_W11_64_V101203148688_20260209R.zip'
        Url='https://dlcdnets.asus.com/pub/ASUS/mb/03CHIPSET/DRV_Chipset_Intel_ARL_TP_W11_64_V101203148688_20260209R.zip'
        HashAlgorithm='SHA256'
        Hash='01FEA73B076AC14A794E00D02F2B435F3F9EC4A8ABD5849FF9DD8DA8EA08CD69'
    }
}

function Get-QualifiedCatalogIds($device) {
    # Never use a class ID, manufacturer alone or a device instance path.
    @($device.HardwareIds | Where-Object {
        $_ -match '^PCI\\VEN_[0-9A-F]{4}&DEV_[0-9A-F]{4}&SUBSYS_[0-9A-F]{8}$' -or
        $_ -match '^USB\\VID_[0-9A-F]{4}&PID_[0-9A-F]{4}(?:&MI_[0-9A-F]{2})?$'
    } | Select-Object -Unique -First 2)
}

function Test-CatalogWindowsVersion($products, $build) {
    if ($build -ge 22000) {
        if ($products -notmatch '\bWindows 11\b') { return $false }
        if ($build -lt 26200 -and $products -match '\b25H2\b') { return $false }
        if ($build -lt 26100 -and $products -match '\b24H2\b') { return $false }
        if ($build -lt 22621 -and $products -match '\b(?:22H2|23H2)\b') { return $false }
        return $true
    }
    return $build -ge 19045 -and $products -match '\bWindows 10\b'
}

function Get-CatalogDetailValue($html, $container) {
    $pattern = '(?is)<div\s+id="' + [regex]::Escape($container) + '"[^>]*>.*?</span>(?<value>.*?)</div>'
    $match = [regex]::Match($html,$pattern)
    if ($match.Success) { [Net.WebUtility]::HtmlDecode(($match.Groups['value'].Value -replace '<[^>]+>',' ').Trim()) }
}

function ConvertFrom-CatalogDetail($html, $id, $title, $hardwareId, $build) {
    if ((Get-CatalogDetailValue $html 'archDiv') -ne 'AMD64' -or
        (Get-CatalogDetailValue $html 'classificationDiv') -ne 'Drivers') { return }
    if (-not (Test-CatalogWindowsVersion (Get-CatalogDetailValue $html 'productsDiv') $build)) { return }
    if ($title -match '\b(firmware|bios|uefi|raid|nvme)\b') { return }
    $block = [regex]::Match($html,'(?is)\bid="driverhwIDs"[^>]*>(.*?)\bid="driverupdateIDs"')
    if (-not $block.Success) { return }
    $decoded = [Net.WebUtility]::HtmlDecode(($block.Groups[1].Value -replace '<[^>]+>', ' '))
    $tokens = @($decoded -split '\s+' | Where-Object { $_ })
    if ($tokens -notcontains $hardwareId) { return }
    $version = Get-VersionFromTitle $title
    if (-not $version) { return }
    [pscustomobject]@{
        Key="catalog-$id"; Id=$id; Title=$title; Version=$version; Kind='CATALOG'
        Source='Catálogo Microsoft'; Ids=@($hardwareId)
        Page="https://www.catalog.update.microsoft.com/ScopedViewInline.aspx?updateid=$id"
    }
}

function Find-CatalogDriverOffers {
    [CmdletBinding()]
    param($devices, $build, $architecture)
    if ($architecture -ne 'AMD64' -or $build -lt 19045) { return }
    $base = 'https://www.catalog.update.microsoft.com'
    $cache = @{}
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $incomplete = $false
    foreach ($device in $devices) {
        foreach ($hardwareId in @(Get-QualifiedCatalogIds $device)) {
            if ($clock.Elapsed.TotalSeconds -ge 50) {
                Write-Warning 'La consulta al Catálogo de Microsoft alcanzó el límite de tiempo.'
                return
            }
            if (-not $cache.ContainsKey($hardwareId)) {
                $cache[$hardwareId] = $null
                try {
                    $search = Invoke-WebRequest -Uri "$base/Search.aspx?q=$([Uri]::EscapeDataString($hardwareId))" -UseBasicParsing -TimeoutSec 7 -MaximumRedirection 0
                    $candidates = [regex]::Matches($search.Content,'(?is)goToDetails\("([a-f0-9-]{36})"\);''[^>]*>\s*([^<]+)')
                    $offers = @(foreach ($candidate in @($candidates | Select-Object -First 5)) {
                        if ($clock.Elapsed.TotalSeconds -ge 50) { $incomplete = $true; break }
                        $id = [guid]::Parse($candidate.Groups[1].Value).ToString()
                        $title = [Net.WebUtility]::HtmlDecode($candidate.Groups[2].Value.Trim())
                        try {
                            $detail = Invoke-WebRequest -Uri "$base/ScopedViewInline.aspx?updateid=$id" -UseBasicParsing -TimeoutSec 7 -MaximumRedirection 0
                            $offer = ConvertFrom-CatalogDetail $detail.Content $id $title $hardwareId $build
                        } catch { $incomplete = $true; continue }
                        if ($offer) { $offer }
                    })
                    $cache[$hardwareId] = $offers | Sort-Object @{ Expression={ [version]$_.Version }; Descending=$true } | Select-Object -First 1
                } catch { $incomplete = $true; continue }
            }
            if ($cache[$hardwareId]) { $cache[$hardwareId]; break }
        }
    }
    if ($incomplete) { Write-Warning 'Algunas consultas al Catálogo de Microsoft no se completaron.' }
}

function Get-CatalogCabUrl($package) {
    $id = [guid]::Parse([string]$package.Id).ToString()
    $updateIds = ConvertTo-Json -InputObject @(@{size=0;languages='';uidInfo=$id;updateID=$id}) -Compress
    $dialog = Invoke-WebRequest -Uri 'https://www.catalog.update.microsoft.com/DownloadDialog.aspx' -Method Post -Body @{updateIDs=$updateIds} -UseBasicParsing -TimeoutSec 12 -MaximumRedirection 0
    $urls = @([regex]::Matches($dialog.Content, 'https?://[^''"\s<>]+\.cab(?=[''"\s<>])') |
        ForEach-Object { [uri]($_.Value -replace '^http:', 'https:') } |
        Where-Object { $_.IdnHost -in @('download.windowsupdate.com','catalog.s.download.windowsupdate.com') } |
        ForEach-Object AbsoluteUri | Sort-Object -Unique)
    if ($urls.Count -ne 1) { throw 'El catálogo no devolvió un único CAB oficial verificable.' }
    return $urls[0]
}

function Expand-AsusChipset($archivePath, $staging) {
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $destination = Join-Path $staging 'controlador'
    [void](New-Item -ItemType Directory -Path $destination)
    $archive = [IO.Compression.ZipFile]::OpenRead($archivePath)
    try {
        foreach ($name in 'AlderLakePCH-SSystem.inf','AlderLakePCH-S.cat') {
            $entry = $archive.Entries | Where-Object { $_.FullName.Replace('\','/') -eq "DriverFiles/$name" } | Select-Object -First 1
            if (-not $entry) { throw "El ZIP oficial no contiene $name." }
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry,(Join-Path $destination $name))
        }
    } finally { $archive.Dispose() }
}

function Test-OfficialInf($infPath, $ids) {
    $inf = Get-Content -LiteralPath $infPath -Raw
    if ($inf -match '(?im)^\s*Class\s*=\s*(Firmware|DiskDrive|HDC|SCSIAdapter|Volume)\b') { return $false }
    # Recheck actual model rows, excluding strings and compatible-class-only matches.
    $amd64 = [regex]::Matches($inf,'(?ims)^\s*\[[^\r\n\]]+\.NTamd64(?:\.[0-9.]*)?\][^\r\n]*\r?\n(.*?)(?=^\s*\[|\z)')
    $modelIds = @(foreach ($section in $amd64) {
        [regex]::Matches($section.Groups[1].Value,'(?im)^[ \t]*[^;\[=\r\n]+=[^,\r\n]+,[ \t]*((?:PCI|USB)\\[^\s,;]+)') |
            ForEach-Object { $_.Groups[1].Value }
    })
    if (-not @($ids | Where-Object { $modelIds -contains $_ }).Count) { return $false }
    $catalog = [regex]::Match($inf,'(?im)^\s*CatalogFile\.NTamd64\s*=\s*([A-Za-z0-9_.-]+\.cat)[ \t]*(?:;|\r?$)')
    if (-not $catalog.Success) { $catalog = [regex]::Match($inf,'(?im)^\s*CatalogFile\s*=\s*([A-Za-z0-9_.-]+\.cat)[ \t]*(?:;|\r?$)') }
    if (-not $catalog.Success) { return $false }
    $catPath = Join-Path (Split-Path -Parent $infPath) $catalog.Groups[1].Value
    if (-not (Test-Path -LiteralPath $catPath -PathType Leaf)) { return $false }
    return (Get-AuthenticodeSignature -LiteralPath $catPath).Status -eq 'Valid'
}
