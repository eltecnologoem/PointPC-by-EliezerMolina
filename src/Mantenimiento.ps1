$script:deviceClasses = @('Net','Bluetooth','MEDIA','Display','HIDClass','Mouse','Keyboard','Image','Camera','Printer')
$script:packageClasses = @('Net','Bluetooth','MEDIA','Display','Image','Camera','Printer')

function Get-DeviceSnapshot {
    $present = @{}
    foreach ($item in Get-PnpDevice -PresentOnly -ErrorAction Stop) { $present[$item.InstanceId] = $true }
    $known = @(Get-PnpDevice -ErrorAction Stop)
    [pscustomobject]@{ Present=$present; Known=$known }
}

function Get-DisconnectedDevices($snapshot) {
    $snapshot.Known | Where-Object {
        -not $snapshot.Present.ContainsKey($_.InstanceId) -and (
            ($_.InstanceId -match '^(PCI|USB|HID|BTHENUM|HDAUDIO)\\' -and $_.Class -in $script:deviceClasses) -or
            ($_.InstanceId -match '^(PCI|ACPI)\\' -and $_.Class -in @('System','Processor'))
        )
    }
}

function Get-OemDrivers {
    Get-WindowsDriver -Online -ErrorAction Stop | Where-Object { $_.Driver -match '^oem\d+\.inf$' }
}

function Get-InfReferences($snapshot) {
    $references = @{}
    foreach ($device in Get-CimInstance Win32_PnPSignedDriver -ErrorAction Stop) {
        if ($device.InfName -match '^oem\d+\.inf$' -and $device.DeviceID) {
            if (-not $references.ContainsKey($device.InfName)) { $references[$device.InfName] = @{} }
            $references[$device.InfName][$device.DeviceID] = $true
        }
    }
    # Win32_PnPSignedDriver can omit non-present instances. Check the PnP binding as well.
    foreach ($property in Get-PnpDeviceProperty -InstanceId @($snapshot.Known.InstanceId) -KeyName 'DEVPKEY_Device_DriverInfPath' -ErrorAction SilentlyContinue) {
        if ($property.Data -match '^oem\d+\.inf$' -and $property.InstanceId) {
            if (-not $references.ContainsKey($property.Data)) { $references[$property.Data] = @{} }
            $references[$property.Data][$property.InstanceId] = $true
        }
    }
    return $references
}

function Get-DriverLineage($driver) {
    '{0}|{1}|{2}' -f [IO.Path]::GetFileName([string]$driver.OriginalFileName), $driver.ProviderName, $driver.ClassName
}

function Get-RetiredDrivers($drivers, $references, $disconnected, $present) {
    $knownAbsent = @{}
    foreach ($device in $disconnected) { $knownAbsent[$device.InstanceId] = $true }
    $eligible = @($drivers | Where-Object {
        -not $_.BootCritical -and $_.OriginalFileName -and $_.ProviderName -and $_.ClassName -in $script:packageClasses
    })
    foreach ($group in @($eligible | Group-Object { Get-DriverLineage $_ })) {
        if ($group.Count -lt 2) { continue }
        # Keep earlier versions in use as recovery candidates for present hardware.
        if ($present -and @($group.Group | Where-Object {
            $refs = $references[$_.Driver]
            $refs -and @($refs.Keys | Where-Object { $present.ContainsKey($_) }).Count
        }).Count) { continue }
        $ordered = @($group.Group | Sort-Object @{Expression={ [version]$_.Version };Descending=$true})
        $newer = $ordered[0]
        foreach ($old in $ordered | Select-Object -Skip 1) {
            if (-not (Test-NewerVersion $newer.Version $old.Version)) { continue }
            $refMap = $references[$old.Driver]
            $users = if ($refMap) { @($refMap.Keys) } else { @() }
            if (@($users | Where-Object { -not $knownAbsent.ContainsKey($_) }).Count) { continue }
            [pscustomobject]@{
                Kind='Driver'; Id=$old.Driver; Name=[IO.Path]::GetFileName($old.OriginalFileName)
                Version=[string]$old.Version; Lineage=(Get-DriverLineage $old)
                Replacement=$newer.Driver; ReplacementVersion=[string]$newer.Version
                Detail="Versión $($old.Version) → $($newer.Version)"
            }
        }
    }
}

function Test-RemovableDisconnectedDevice($device, $drivers, $references) {
    if ($device.Class -in $script:deviceClasses) { return $true }
    if ($device.Class -ne 'System') { return $false }
    return [bool]($drivers | Where-Object {
        -not $_.BootCritical -and $_.ClassName -eq 'System' -and $references[$_.Driver] -and
        $references[$_.Driver].ContainsKey($device.InstanceId)
    } | Select-Object -First 1)
}

function Get-DetachedDriverPackages($drivers, $references, $disconnected) {
    $absent = @{}
    foreach ($device in $disconnected) { $absent[$device.InstanceId] = $true }
    foreach ($driver in $drivers) {
        if ($driver.BootCritical -or $driver.ClassName -notin ($script:packageClasses + 'System')) { continue }
        $refs = $references[$driver.Driver]
        if (-not $refs -or @($refs.Keys | Where-Object { -not $absent.ContainsKey($_) }).Count) { continue }
        [pscustomobject]@{
            Kind='Driver'; Id=$driver.Driver; Name=[IO.Path]::GetFileName($driver.OriginalFileName)
            Version=[string]$driver.Version; Lineage=(Get-DriverLineage $driver); Detached=$true
            DeviceIds=@($refs.Keys); Detail="Solo lo usan $($refs.Count) dispositivos ausentes. Selecciona también esos dispositivos."
        }
    }
}

function Get-PresentHardwareIds($snapshot) {
    @(Get-CimInstance Win32_PnPEntity -ErrorAction Stop | Where-Object {
        $_.DeviceID -and $snapshot.Present.ContainsKey($_.DeviceID)
    } | ForEach-Object { @($_.HardwareID) + @($_.CompatibleID) } | Where-Object { $_ } | Sort-Object -Unique)
}

function Test-DriverUnusedOnPresentHardware($driver, $hardwareIds) {
    if (-not $driver.OriginalFileName -or -not (Test-Path -LiteralPath $driver.OriginalFileName -PathType Leaf)) { return $false }
    $inf = Get-Content -LiteralPath $driver.OriginalFileName -Raw -ErrorAction Stop
    if (-not $hardwareIds.Count -or $inf -notmatch '(?im)^[^;\r\n]*=[^,\r\n]+,[ \t]*(PCI|USB|HID|HDAUDIO|ACPI|BTHENUM)\\') {
        return $false
    }
    foreach ($id in $hardwareIds) {
        if ($inf.IndexOf($id,[StringComparison]::OrdinalIgnoreCase) -ge 0) { return $false }
    }
    return $true
}

function Get-UnusedDriverPackages($drivers,$references,$hardwareIds) {
    foreach ($driver in $drivers) {
        if ($driver.BootCritical -or $driver.ClassName -notin ($script:packageClasses + 'System') -or $references[$driver.Driver]) { continue }
        if (-not (Test-DriverUnusedOnPresentHardware $driver $hardwareIds)) { continue }
        [pscustomobject]@{
            Kind='Driver'; Id=$driver.Driver; Name=[IO.Path]::GetFileName($driver.OriginalFileName)
            Version=[string]$driver.Version; Lineage=(Get-DriverLineage $driver); Detached=$true
            DeviceIds=@(); Detail="Versión $($driver.Version) · ningún dispositivo actual coincide"
        }
    }
}

function Get-AliasCandidates($adapters, $physical, $present) {
    $active = @($physical | Where-Object {
        $_.PnPDeviceID -and $present.ContainsKey($_.PnPDeviceID) -and $_.InterfaceGuid
    })
    foreach ($adapter in $active | Sort-Object @{Expression={ $_.Status -ne 'Up' }}, Name) {
        if ($adapter.Name -notmatch '^(Wi[-‑ ]?Fi|Ethernet|WLAN|Conexión de área local)\s+[1-9]\d*$') { continue }
        $base = $adapter.Name -replace '\s+\d+$',''
        $occupied = @($adapters | Where-Object { $_.Name -eq $base })
        if (@($occupied | Where-Object { -not $_.PnPDeviceID -or $present.ContainsKey($_.PnPDeviceID) }).Count) { continue }
        [pscustomobject]@{
            Kind='Alias'; Id=[string]$adapter.InterfaceGuid; PnpId=[string]$adapter.PnPDeviceID
            Name=[string]$adapter.Name; NewName=$base
            Detail=$(if ($occupied.Count) { "→ $base si se libera el nombre" } else { "→ $base" })
        }
    }
}

function Get-MaintenancePlan($progress) {
    $build = [int](Get-CimInstance Win32_OperatingSystem -ErrorAction Stop).BuildNumber
    if ($build -lt 19041) { throw 'El mantenimiento requiere Windows 10 versión 2004 o posterior.' }
    $progress.Text = 'Identificando dispositivos que Windows conserva como desconectados…'
    $snapshot = Get-DeviceSnapshot
    $disconnected = @(Get-DisconnectedDevices $snapshot)
    $warnings = @()
    $drivers = @()
    $references = @{}
    $progress.Text = 'Comparando paquetes antiguos y referencias de dispositivos…'
    try { $drivers = @(Get-OemDrivers); $references = Get-InfReferences $snapshot }
    catch { $warnings += 'Windows solo permitió revisar dispositivos. Para ver los paquetes OEM, abre PointPC como administrador.' }
    $removable = @($disconnected | Where-Object { Test-RemovableDisconnectedDevice $_ $drivers $references })
    $removableById = @{}
    foreach ($item in $removable) { $removableById[$item.InstanceId] = $true }
    $rows = @(foreach ($device in $disconnected) {
        $canRemove = $removableById.ContainsKey($device.InstanceId)
        [pscustomobject]@{
            Kind=$(if ($canRemove) { 'Device' } else { 'Protected' }); Id=$device.InstanceId
            Name=$(if ($device.FriendlyName) { $device.FriendlyName } else { $device.InstanceId })
            Detail=$(if ($canRemove) { "$($device.Class) · desconectado" } else { "$($device.Class) · desconectado, protegido" })
        }
    })
    $detached = @(Get-DetachedDriverPackages $drivers $references $removable)
    $rows += $detached
    $retired = @(Get-RetiredDrivers $drivers $references $removable $snapshot.Present | Where-Object { $detached.Id -notcontains $_.Id })
    $rows += $retired
    if ($drivers.Count) {
        try {
            $knownPackages = @($detached.Id) + @($retired.Id)
            $rows += @(Get-UnusedDriverPackages $drivers $references @(Get-PresentHardwareIds $snapshot) |
                Where-Object { $knownPackages -notcontains $_.Id })
        } catch { $warnings += 'Windows no permitió comprobar todos los paquetes sin dispositivo asociado.' }
    }
    try {
        $rows += @(Get-AliasCandidates @(Get-NetAdapter -IncludeHidden -ErrorAction Stop) @(Get-NetAdapter -Physical -ErrorAction Stop) $snapshot.Present)
    } catch { $warnings += 'Windows no permitió consultar los nombres de red.' }
    [pscustomobject]@{ Items=$rows; Warning=$warnings -join ' ' }
}

function Invoke-MaintenancePlan($items, $root, $progress) {
    $reportDir = Join-Path $root ('Mantenimiento-' + (Get-Date -Format 'yyyyMMdd-HHmmss') + '-' + [guid]::NewGuid().ToString('N').Substring(0,6))
    [void](New-Item -ItemType Directory -Path $reportDir -Force)
    $log = Join-Path $reportDir 'Resultado.txt'
    $pnp = Join-Path $env:SystemRoot 'System32\pnputil.exe'
    $results = @(foreach ($kind in 'Device','Driver','Alias') {
        foreach ($item in @($items | Where-Object Kind -eq $kind)) {
            if ($progress.CancelRequested) { break }
            $progress.Text = "Aplicando mantenimiento: $($item.Name)"
            $outcome = 'Aplicado'
            try {
                if ($kind -eq 'Device') {
                    $snapshot = Get-DeviceSnapshot
                    $device = Get-DisconnectedDevices $snapshot | Where-Object InstanceId -eq $item.Id | Select-Object -First 1
                    if (-not $device -or ($device.Class -eq 'System' -and
                        -not (Test-RemovableDisconnectedDevice $device @(Get-OemDrivers) (Get-InfReferences $snapshot)))) {
                        throw 'El dispositivo ya no cumple las condiciones de retirada.'
                    }
                    $output = & $pnp /remove-device $item.Id
                    $code = $LASTEXITCODE
                    $output | Add-Content -LiteralPath $log -Encoding UTF8
                    if ($code -eq 3010 -or $code -eq 1641) { $outcome = 'Reinicio pendiente' }
                    elseif ($code -ne 0) { throw "Windows devolvió el código $code." }
                } elseif ($kind -eq 'Driver') {
                    $snapshot = Get-DeviceSnapshot
                    $drivers = @(Get-OemDrivers)
                    $references = Get-InfReferences $snapshot
                    $driver = $drivers | Where-Object Driver -eq $item.Id | Select-Object -First 1
                    $allowed = if ($item.Detached) {
                        $driver -and -not $driver.BootCritical -and $driver.ClassName -in ($script:packageClasses + 'System') -and
                        -not $references[$item.Id] -and (Get-DriverLineage $driver) -eq $item.Lineage -and
                        [string]$driver.Version -eq $item.Version -and
                        -not @($snapshot.Known | Where-Object { $item.DeviceIds -contains $_.InstanceId }).Count
                    } else {
                        Get-RetiredDrivers $drivers $references @() $snapshot.Present | Where-Object {
                            $_.Id -eq $item.Id -and $_.Lineage -eq $item.Lineage -and $_.Version -eq $item.Version
                        }
                    }
                    if (-not $allowed -or -not (Test-DriverUnusedOnPresentHardware $driver @(Get-PresentHardwareIds $snapshot))) {
                        throw 'El paquete podría servir a un dispositivo actual o conserva referencias. Se mantuvo como respaldo.'
                    }
                    $backup = Join-Path $reportDir ('Respaldo-' + $item.Id)
                    [void](New-Item -ItemType Directory -Path $backup)
                    $output = & $pnp /export-driver $item.Id $backup
                    $code = $LASTEXITCODE
                    $output | Add-Content -LiteralPath $log -Encoding UTF8
                    if ($code -ne 0 -or -not (Get-ChildItem -LiteralPath $backup -Filter '*.inf' -File -Recurse)) {
                        throw 'No se pudo respaldar el paquete.'
                    }
                    $output = & $pnp /delete-driver $item.Id
                    $code = $LASTEXITCODE
                    $output | Add-Content -LiteralPath $log -Encoding UTF8
                    if ($code -eq 3010 -or $code -eq 1641) { $outcome = 'Reinicio pendiente' }
                    elseif ($code -ne 0) { throw "Windows conservó el paquete (código $code)." }
                } else {
                    $physical = @(Get-NetAdapter -Physical -ErrorAction Stop)
                    $present = @{}
                    foreach ($device in Get-PnpDevice -PresentOnly -ErrorAction Stop) { $present[$device.InstanceId] = $true }
                    $all = @(Get-NetAdapter -IncludeHidden -ErrorAction Stop)
                    $allowed = Get-AliasCandidates $all $physical $present | Where-Object {
                        $_.Id -eq $item.Id -and $_.Name -eq $item.Name -and $_.NewName -eq $item.NewName -and $_.PnpId -eq $item.PnpId
                    }
                    if (-not $allowed -or $all.Name -contains $item.NewName) { throw 'El nombre base no está libre o el adaptador cambió.' }
                    $adapter = $physical | Where-Object { [string]$_.InterfaceGuid -eq $item.Id } | Select-Object -First 1
                    Rename-NetAdapter -InputObject $adapter -NewName $item.NewName -Confirm:$false -ErrorAction Stop
                }
            } catch { $outcome = "Omitido: $($_.Exception.Message)" }
            "$($item.Kind) | $($item.Id) | $($item.Name) | $($item.Detail) | $outcome" | Add-Content -LiteralPath $log -Encoding UTF8
            [pscustomobject]@{ Kind=$item.Kind; Id=$item.Id; Outcome=$outcome }
        }
    })
    [pscustomobject]@{ Items=$results; Log=$log }
}
