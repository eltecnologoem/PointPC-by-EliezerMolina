. (Join-Path $PSScriptRoot 'Progreso.ps1')
. (Join-Path $PSScriptRoot 'FuentesOficiales.ps1')
. (Join-Path $PSScriptRoot 'Recuperacion.ps1')

function Get-IntelPackages {
    @(
        [pscustomobject]@{
            Key='intel-graficos-7092'; Kind='EXE'; Version='32.0.101.7092'
            File='gfx_win_101.7092.exe'; Url='https://downloadmirror.intel.com/929468/gfx_win_101.7092.exe'
            Page='https://www.intel.com/content/www/us/en/download/864990/929468/intel-11th-14th-gen-processor-graphics-windows.html'
            Hash='35a863fc2ace37e267a1602eb992e54f909dbce6122b7224ad500301bbdb2389c38741800ffc4e389d91e1444bc96c2e26ee4283c97c4a7c7060064724385b9d'
        }
        [pscustomobject]@{
            Key='intel-wifi-2480'; Kind='ZIP'; Version='24.80.0.2'
            File='WiFi-24.80.0-Driver64-Win10-Win11.zip'; Url='https://downloadmirror.intel.com/930341/WiFi-24.80.0-Driver64-Win10-Win11.zip'
            Page='https://www.intel.com/content/www/us/en/download/18231/intel-proset-wireless-software-and-wi-fi-drivers-for-it-administrators.html'
            Hash='f21b10f08bfd29b6c89784b1648eda9486c41b0bc29f6c8ffd9a80f37605654d06fed15aa86d362286ce85b6bf36aae9f74eddeb9984a98aa7504f8eba8525e6'
        }
    )
}

function Find-IntelPackage($device, $build, $architecture, $packages, $wifiIds) {
    if ($architecture -ne 'AMD64' -or $build -lt 19045) { return }
    if ($device.Ids -contains 'PCI\VEN_8086&DEV_9A68') { return $packages[0] }
    foreach ($id in $device.Ids) {
        if ($wifiIds.ContainsKey($id)) { return $packages[1] }
    }
}

function Get-VersionFromTitle($title) {
    if ($title -match '(?:^|[\s(-])(\d+(?:\.\d+){1,3})\)?\s*$') { return $Matches[1] }
}

function Test-NewerVersion($candidate, $installed) {
    $a = $null; $b = $null
    if ([version]::TryParse($candidate, [ref]$a) -and [version]::TryParse($installed, [ref]$b)) {
        return $a -gt $b
    }
    return $false
}

function Get-VendorPage($manufacturer, $model, $cpu) {
    if ($model -match '\bMP200\b' -and $cpu -match 'i5-11400H') {
        return 'https://support.blackview.hk/product/mp200i5-11400h'
    }
    switch -Regex ($manufacturer) {
        'Blackview' { 'https://support.blackview.hk/'; break }
        'Dell' { 'https://www.dell.com/support/home/'; break }
        'HP|Hewlett-Packard' { 'https://support.hp.com/drivers'; break }
        'Lenovo' { 'https://pcsupport.lenovo.com/'; break }
        'ASUS|ASUSTeK' { 'https://www.asus.com/support/download-center/'; break }
        'Acer' { 'https://www.acer.com/support/drivers-and-manuals'; break }
    }
}

function Get-MicrosoftOffers($session) {
    $searcher = $session.CreateUpdateSearcher()
    $result = $searcher.Search("IsInstalled=0 and Type='Driver' and IsHidden=0")
    for ($i = 0; $i -lt $result.Updates.Count; $i++) {
        $result.Updates.Item($i)
    }
}

function ConvertTo-Offer($update) {
    $id = [string]$update.Identity.UpdateID
    $ids = @()
    $class = [string]$update.DriverClass
    if ($class -eq 'Firmware' -or $update.Title -match '\b(BIOS|firmware|UEFI)\b') { return }
    if ($update.DriverHardwareID) { $ids += [string]$update.DriverHardwareID }
    try {
        $matchesCollection = $update.WindowsDriverUpdateEntries
        for ($i = 0; $i -lt $matchesCollection.Count; $i++) {
            $entry = $matchesCollection.Item($i)
            if ($entry.DriverHardwareID -and $entry.DriverClass -ne 'Firmware') { $ids += [string]$entry.DriverHardwareID }
        }
    } catch { }
    if (-not $ids.Count) { return }
    $revision = [int]$update.Identity.RevisionNumber
    $terms = if (-not $update.EulaAccepted) { [string]$update.EulaText }
    [pscustomobject]@{
        Key="wu-$id-$revision"; Id=$id; Revision=$revision; Kind='WU'
        Title=[string]$update.Title; Version=(Get-VersionFromTitle $update.Title)
        Ids=@($ids | Select-Object -Unique); Terms=$terms
        Page="https://www.catalog.update.microsoft.com/ScopedViewInline.aspx?updateid=$id"
    }
}

function Test-DeviceSearchable($device) {
    return $device.Code -notin @(14,22,45) -and $device.Class -ne 'Firmware' -and @($device.Ids | Where-Object { $_ }).Count -gt 0
}

function Get-DeviceState($device, $found) {
    if ($device.Code -eq 22) { return 'Deshabilitado en Windows' }
    if ($device.NeedsDriver) { return 'Falta controlador' }
    if ($device.Code -ne 0) { return "Error de dispositivo · código $($device.Code)" }
    if ($found) { return 'Actualización disponible' }
    return 'Sin actualización confirmada'
}

function Merge-DriverResults($devices, $offers, $build, $architecture, $board) {
    $packages = @(Get-IntelPackages)
    $wifiIds = @{}
    foreach ($id in Get-Content -LiteralPath (Join-Path $PSScriptRoot 'Intel-WiFi-2480-IDs.txt')) {
        $wifiIds[$id] = $true
    }
    $byId = @{}
    foreach ($offer in $offers) {
        foreach ($id in $offer.Ids) {
            if (-not $byId.ContainsKey($id)) { $byId[$id] = @() }
            $byId[$id] += $offer
        }
    }
    foreach ($device in $devices) {
        $found = $null
        if (Test-DeviceSearchable $device) {
            foreach ($id in $device.Ids) {
                $found = $byId[$id] | Where-Object {
                    $_.Kind -ne 'CATALOG' -and (-not $_.Version -or -not $device.Version -or $device.Code -ne 0 -or
                    (Test-NewerVersion $_.Version $device.Version))
                } | Select-Object -First 1
                if ($found) { break }
            }
            if (-not $found -and $device.NeedsDriver) { $found = Get-AsusChipsetOffer $device $build $architecture $board }
            $intel = Find-IntelPackage $device $build $architecture $packages $wifiIds
            if (-not $found -and $intel -and
                ($device.NeedsDriver -or (Test-NewerVersion $intel.Version $device.Version) -or ($device.Code -ne 0 -and $intel.Version -eq $device.Version))) { $found = $intel }
            if (-not $found) {
                foreach ($id in $device.Ids) {
                    $found = $byId[$id] | Where-Object { $_.Kind -eq 'CATALOG' -and
                        ($device.NeedsDriver -or (Test-NewerVersion $_.Version $device.Version) -or ($device.Code -ne 0 -and $_.Version -eq $device.Version)) } | Select-Object -First 1
                    if ($found) { break }
                }
            }
        }
        $state = Get-DeviceState $device $found
        $manualPage = if ($device.Ids -contains 'PCI\VEN_8086&DEV_2723') {
            'https://www.intel.com/content/www/us/en/products/sku/189347/intel-wifi-6-ax200-gig/downloads.html'
        }
        [pscustomobject]@{
            Device=$device; Package=$found; State=$state
            ManualPage=$manualPage
            Source=$(if ($found.Source) { $found.Source } elseif ($found.Kind -eq 'WU') { 'Windows Update' } elseif ($found) { 'Intel' } else { 'Por confirmar' })
            Available=$(if ($found.Version) { $found.Version } elseif ($found) { 'Ofrecida por Windows' } else { 'Sin coincidencia' })
        }
    }
}

function Get-DriverInventory($progress) {
    $progress.Text = 'Identificando dispositivos y versiones instaladas…'
    $computer = Get-CimInstance Win32_ComputerSystem
    $board = Get-CimInstance Win32_BaseBoard | Select-Object -First 1
    $cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
    $os = Get-CimInstance Win32_OperatingSystem
    $architecture = [Environment]::GetEnvironmentVariable('PROCESSOR_ARCHITECTURE')
    $present = @{}
    foreach ($item in Get-PnpDevice -PresentOnly) { $present[$item.InstanceId] = $true }
    $versions = @{}
    foreach ($item in Get-CimInstance Win32_PnPSignedDriver) {
        if ($item.DeviceID) { $versions[$item.DeviceID] = $item }
    }
    $devices = @(foreach ($d in Get-CimInstance Win32_PnPEntity) {
        if ($d.DeviceID -and $present.ContainsKey($d.DeviceID)) {
            $driver = $versions[$d.DeviceID]
            $code = [int]$d.ConfigManagerErrorCode
            $ids = @(@($d.HardwareID) + @($d.CompatibleID) | Where-Object { $_ } | Select-Object -Unique)
            if ($code -eq 0 -and ($d.PNPClass -eq 'Firmware' -or -not $ids.Count -or $d.DeviceID -notmatch '^(PCI|USB|HID|HDAUDIO|ACPI|BTHENUM)\\')) { continue }
            [pscustomobject]@{
                Name=$(if ($d.Name) { $d.Name } else { $d.DeviceID })
                Ids=$ids; HardwareIds=@($d.HardwareID | Where-Object { $_ }); Class=$d.PNPClass; Code=$code
                NeedsDriver=($code -eq 28)
                Version=$driver.DriverVersion; Inf=$driver.InfName; Instance=$d.DeviceID
            }
        }
    })
    [pscustomobject]@{
        Devices=$devices
        Build=[int]$os.BuildNumber
        Architecture=$architecture
        Board=$board.Product
        Machine="$(if ($board.Product -and $computer.Model -match '^System Product Name$') { $board.Product } else { "$($computer.Manufacturer) $($computer.Model)" })  ·  $($os.Caption)"
        Vendor=(Get-VendorPage $computer.Manufacturer $computer.Model $cpu.Name)
    }
}

function Find-WindowsDriverOffer($session, $package) {
    $id = [guid]::Parse([string]$package.Id).ToString()
    $revision = [int]$package.Revision
    $searcher = $session.CreateUpdateSearcher()
    $searcher.Online = $false
    $result = $searcher.Search("UpdateID='$id' and RevisionNumber=$revision and Type='Driver' and IsInstalled=0 and IsHidden=0")
    if ($result.Updates.Count -gt 0) { return $result.Updates.Item(0) }
}

function Copy-UpdateFiles($update, $destination) {
    if ($update.BundledUpdates.Count) {
        for ($i = 0; $i -lt $update.BundledUpdates.Count; $i++) {
            $child = Join-Path $destination "grupo-$i"
            [void](New-Item -ItemType Directory -Path $child)
            Copy-UpdateFiles ($update.BundledUpdates.Item($i)) $child
        }
    } else { $update.CopyFromCache($destination, $false) }
}

function Test-IntelExecutable($file) {
    $sig = Get-AuthenticodeSignature -LiteralPath $file
    return $sig.Status -eq 'Valid' -and $sig.SignerCertificate.Subject -match '(?:^|,\s*)CN=Intel Corporation(?:,|$)'
}

function Save-DriverPackages($packages, $root, $localFolder, $progress) {
    $session = $null
    for ($i = 0; $i -lt $packages.Count; $i++) {
        if ($progress.CancelRequested) { break }
        $pkg = $packages[$i]
        $progress.Text = "Preparando paquete $($i + 1) de $($packages.Count)…"
        Set-PackageProgress $progress $pkg.Key 0 'Preparando descarga'
        $staging = $null
        try {
            $staging = Join-Path $root ('.parcial-' + [guid]::NewGuid().ToString('N'))
            [void](New-Item -ItemType Directory -Path $staging -Force)
            if ($pkg.Kind -eq 'WU') {
                if (-not $session) {
                    $session = New-Object -ComObject Microsoft.Update.Session
                    $session.ClientApplicationID = 'PointPC by EliezerMolina'
                }
                $update = Find-WindowsDriverOffer $session $pkg
                if (-not $update) { throw 'Windows Update ya no encuentra la revisión ofrecida. Vuelve a buscar para actualizar la lista.' }
                if (-not $update.EulaAccepted) {
                    if (-not $pkg.Terms -or [string]$update.EulaText -cne $pkg.Terms) { throw 'Los términos cambiaron. Vuelve a revisar el equipo.' }
                    $update.AcceptEula()
                }
                $collection = New-Object -ComObject Microsoft.Update.UpdateColl
                [void]$collection.Add($update)
                $downloader = $session.CreateUpdateDownloader()
                $downloader.Updates = $collection
                $download = Invoke-WuaPackageDownload $downloader $progress $pkg.Key
                if (-not $update.IsDownloaded) { throw "Windows Update devolvió el código $($download.ResultCode)." }
                Set-PackageProgress $progress $pkg.Key 90 'Extrayendo archivos'
                Copy-UpdateFiles $update $staging
                $cabs = @(Get-ChildItem -LiteralPath $staging -Filter '*.cab' -Recurse -File)
                for ($j = 0; $j -lt $cabs.Count; $j++) {
                    $out = Join-Path $staging "extraido-$j"
                    [void](New-Item -ItemType Directory -Path $out)
                    & "$env:SystemRoot\System32\expand.exe" '-F:*' $cabs[$j].FullName $out | Out-Null
                    if ($LASTEXITCODE -ne 0) { throw 'No se pudo extraer el controlador de Windows Update.' }
                }
            } elseif ($pkg.Kind -eq 'CATALOG') {
                $cab = Join-Path $staging 'controlador-microsoft.cab'
                $url = Get-CatalogCabUrl $pkg
                $payload = [pscustomobject]@{Url=$url; Kind='CATALOG'; Key=$pkg.Key; Source=$pkg.Source}
                Save-OfficialPayload $payload $cab $null $progress
                $digest = [regex]::Match(([uri]$url).AbsolutePath,'(?i)_([a-f0-9]{40})\.cab$')
                if ($digest.Success -and (Get-FileHash -LiteralPath $cab -Algorithm SHA1).Hash -ne $digest.Groups[1].Value) {
                    throw 'El CAB difiere de la huella del enlace de Microsoft.'
                }
                $out = Join-Path $staging 'controlador'
                [void](New-Item -ItemType Directory -Path $out)
                & "$env:SystemRoot\System32\expand.exe" '-F:*' $cab $out | Out-Null
                if ($LASTEXITCODE -ne 0) { throw 'No se pudo extraer el CAB de Microsoft.' }
            } else {
                $file = Join-Path $staging $pkg.File
                $local = Join-Path $localFolder $pkg.File
                Save-OfficialPayload $pkg $file $local $progress
                Set-PackageProgress $progress $pkg.Key 92 'Verificando archivo'
                $algorithm = if ($pkg.HashAlgorithm) { $pkg.HashAlgorithm } else { 'SHA512' }
                if ((Get-FileHash -LiteralPath $file -Algorithm $algorithm).Hash -ne $pkg.Hash) { throw 'El archivo difiere de la huella publicada por el fabricante.' }
                if ($pkg.Kind -eq 'ZIP') {
                    Expand-Archive -LiteralPath $file -DestinationPath (Join-Path $staging 'controlador')
                } elseif ($pkg.Kind -eq 'ASUSZIP') {
                    Expand-AsusChipset $file $staging
                } elseif (-not (Test-IntelExecutable $file)) { throw 'Windows no pudo validar la firma de Intel.' }
            }
            Set-PackageProgress $progress $pkg.Key 95 'Verificando firmas y huellas'
            $infs = @(Get-ChildItem -LiteralPath $staging -Filter '*.inf' -Recurse -File)
            $approved = $null
            if ($pkg.Kind -in @('ASUSZIP','CATALOG')) {
                $infs = @($infs | Where-Object { Test-OfficialInf $_.FullName $pkg.Ids })
                if (-not $infs.Count) { throw 'Ningún INF firmado confirma el identificador de hardware buscado.' }
                $approved = @($infs | ForEach-Object { $_.FullName.Substring($staging.Length + 1) })
            }
            if ($pkg.Kind -ne 'EXE') {
                if (-not $infs.Count) { throw 'El paquete descargado no incluye un controlador INF utilizable.' }
                $cats = @(Get-ChildItem -LiteralPath $staging -Filter '*.cat' -Recurse -File)
                if (-not $cats.Count -or -not ($cats | Where-Object { (Get-AuthenticodeSignature -LiteralPath $_.FullName).Status -eq 'Valid' } | Select-Object -First 1)) {
                    throw 'El paquete no contiene un catálogo con firma válida.'
                }
            }
            $files = @(Get-ChildItem -LiteralPath $staging -Recurse -File | ForEach-Object {
                [pscustomobject]@{ Path=$_.FullName.Substring($staging.Length + 1); Hash=(Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash }
            })
            $files | ForEach-Object { "$($_.Hash)  $($_.Path)" } | Set-Content -LiteralPath (Join-Path $staging 'SHA256.txt') -Encoding UTF8
            $origin = @("Fuente: $($pkg.Page)", "Versión: $($pkg.Version)")
            if ($pkg.Hash) { $origin += "Huella publicada: $($pkg.Hash)" }
            $origin | Set-Content -LiteralPath (Join-Path $staging 'Origen.txt') -Encoding UTF8
            $dir = Join-Path $root ($pkg.Key + '-' + (Split-Path -Leaf $staging).Substring(9, 8))
            Move-Item -LiteralPath $staging -Destination $dir
            $staging = $null
            Set-PackageProgress $progress $pkg.Key 100 'Listo para instalar' -Settled
            [pscustomobject]@{ Package=$pkg; Directory=$dir; Files=$files; ApprovedInfs=$approved; Error=$null }
        } catch {
            $errorText = $_.Exception.Message
            if ($staging -and (Test-Path -LiteralPath $staging)) {
                # Preserve failed downloads separately from verified packages.
                $failedName = 'incompleto-' + (Split-Path -Leaf $staging).Substring(9)
                Rename-Item -LiteralPath $staging -NewName $failedName -ErrorAction SilentlyContinue
            }
            $last = if ($progress.ContainsKey('Packages')) { $progress.Packages[$pkg.Key].Percent } else { 0 }
            Set-PackageProgress $progress $pkg.Key $last 'Error de descarga' -Settled -Failed
            [pscustomobject]@{ Package=$pkg; Error=$errorText }
        }
    }
}

function Install-DriverPackages($prepared, $progress) {
    $ordered = @($prepared | Sort-Object @{Expression={$_.Package.Kind -eq 'EXE'}})
    for ($i = 0; $i -lt $ordered.Count; $i++) {
        if ($progress.CancelRequested) { break }
        $item = $ordered[$i]
        $key = $item.Package.Key
        $progress.Text = "Comprobando e instalando paquete $($i + 1) de $($ordered.Count)…"
        Set-PackageProgress $progress $key 0 'Verificando archivos'
        $needsDownload = $true
        $reboot = $false
        try {
            $verified = 0
            foreach ($file in $item.Files) {
                $path = Join-Path $item.Directory $file.Path
                if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne $file.Hash) { throw "Cambió el archivo $($file.Path)." }
                $verified++
                Set-PackageProgress $progress $key ([Math]::Floor(20 * $verified / $item.Files.Count)) 'Verificando archivos'
            }
            $log = Join-Path $item.Directory 'Instalacion.txt'
            $needsDownload = $false
            if ($item.Package.Kind -eq 'EXE') {
                $exe = Join-Path $item.Directory $item.Package.File
                if (-not (Test-IntelExecutable $exe)) { throw 'Firma Intel no válida.' }
                $progress.Text = 'Completa la instalación de gráficos en la ventana de Intel.'
                Set-PackageProgress $progress $key 20 'Esperando al instalador Intel'
                $process = Start-Process -FilePath $exe -Wait -PassThru
                "Instalador Intel: código $($process.ExitCode)" | Set-Content -LiteralPath $log -Encoding UTF8
                if ($process.ExitCode -notin @(0, 3010, 1641)) { throw "El instalador Intel terminó con código $($process.ExitCode)." }
                $reboot = $process.ExitCode -ne 0
            } else {
                # PnPUtil verifies catalog membership and applies Windows driver ranking.
                $infs = @($item.Files | Where-Object { [IO.Path]::GetExtension($_.Path) -eq '.inf' -and
                    ($item.Package.Kind -notin @('ASUSZIP','CATALOG') -or $item.ApprovedInfs -contains $_.Path) })
                if (-not $infs.Count) { throw 'El paquete no contiene archivos INF instalables.' }
                $installed = 0
                foreach ($inf in $infs) {
                    Set-PackageProgress $progress $key (20 + [Math]::Floor(80 * $installed / $infs.Count)) "Aplicando INF $($installed + 1) de $($infs.Count)"
                    $output = & "$env:SystemRoot\System32\pnputil.exe" /add-driver (Join-Path $item.Directory $inf.Path) /install 2>&1
                    $code = $LASTEXITCODE
                    @("INF: $($inf.Path) ($code)", $output) | Add-Content -LiteralPath $log -Encoding UTF8
                    if ($code -notin @(0, 3010, 1641)) { throw "Windows devolvió el código $code. Consulta Instalacion.txt." }
                    if ($code -in @(3010, 1641)) { $reboot = $true }
                    $installed++
                }
            }
            Set-PackageProgress $progress $key 100 'Procesado por Windows' -Settled
            [pscustomobject]@{ Package=$item.Package; Error=$null; Reboot=$reboot }
        } catch {
            $errorText = $_.Exception.Message
            $last = if ($progress.ContainsKey('Packages')) { $progress.Packages[$key].Percent } else { 0 }
            Set-PackageProgress $progress $key $last 'Error de instalación' -Settled -Failed
            [pscustomobject]@{ Package=$item.Package; Error=$errorText; Reboot=$reboot; NeedsDownload=$needsDownload }
        }
    }
}

function Invoke-DriverInstallation($prepared, $progress) {
    $outcomes = @(Install-DriverPackages $prepared $progress)
    if ($progress.CancelRequested) { return [pscustomobject]@{ Items=$outcomes; Inventory=$null } }
    $progress.Text = 'Comprobando en Windows el estado de los dispositivos…'
    $verification = $null
    try {
        if ($outcomes | Where-Object { -not $_.Error } | Select-Object -First 1) {
            try { & "$env:SystemRoot\System32\pnputil.exe" /scan-devices 2>&1 | Out-Null } catch { }
        }
        $verification = Get-DriverInventory $progress
    } catch { }
    [pscustomobject]@{ Items=$outcomes; Inventory=$verification }
}
