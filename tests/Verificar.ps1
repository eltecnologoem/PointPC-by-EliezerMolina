$ErrorActionPreference = 'Stop'
$folder = Join-Path (Split-Path -Parent $PSScriptRoot) 'src'
. (Join-Path $folder 'Motor.ps1')
. (Join-Path $folder 'Flujo.ps1')
. (Join-Path $folder 'Mantenimiento.ps1')
. (Join-Path $folder 'Licencias.ps1')
. (Join-Path $folder 'Optimizacion.ps1')

function Test-Condition($test, $message) {
    if (-not $test) { throw $message }
}

Test-Condition (-not (Get-WorkflowAction Select 0 0)) 'No se debe buscar con una selección vacía.'
Test-Condition ((Get-WorkflowAction Select 1 0) -eq 'Search') 'Un dispositivo seleccionado debe habilitar la búsqueda.'
Test-Condition ((Get-WorkflowAction Results 2 1) -eq 'Download') 'La descarga precede a la instalación.'
Test-Condition ((Get-WorkflowAction Results 2 0) -eq 'Install') 'Los paquetes listos habilitan la autorización.'
Test-Condition ((Get-WorkflowAction Results 2 0 0) -eq 'Search') 'Sin paquetes, los dispositivos seleccionados pueden volver a buscarse.'
$terms = [pscustomobject]@{Key='test-terms'; Kind='WU'; Terms='Primera versión'}
$first = Get-DriverTermsKey $terms
$terms.Terms = 'Segunda versión'
Test-Condition ($first -and $first -ne (Get-DriverTermsKey $terms)) 'Windows Update debe solicitar consentimiento si cambia el texto de los términos.'
$device = [pscustomobject]@{ Code=10; Class='Net'; Version='1.0'; Instance='PCI\VEN_1234&DEV_5678\EXAMPLE' }
Test-Condition ((Get-DeviceAdvice $device) -like '*controlador anterior*') 'El código 10 debe sugerir un paso de recuperación.'
Test-Condition (Test-DriverRollbackDevice $device) 'El adaptador con versión activa debe admitir recuperación.'
$device.Class = 'SCSIAdapter'
Test-Condition (-not (Test-DriverRollbackDevice $device)) 'El flujo de recuperación debe proteger los controladores de almacenamiento.'
$device | Add-Member NoteProperty Ids @('PCI\VEN_1234&DEV_5678')
Test-Condition (-not (Test-OptimizationTarget $device)) 'La optimización debe conservar el controlador de almacenamiento.'
$device.Class = 'Net'
$device.Code = 0
$offer = [pscustomobject]@{ Device=$device; Package=[pscustomobject]@{Version='2.0'} }
Test-Condition (Test-OptimizationOffer $offer) 'La optimización debe incluir versiones posteriores para dispositivos sanos.'
$offer.Package.Version = '1.0'
Test-Condition (-not (Test-OptimizationOffer $offer)) 'No se debe reinstalar la misma versión si el dispositivo no tiene errores.'
$device.Code = 10
Test-Condition (Test-OptimizationOffer $offer) 'Un dispositivo con error puede reintentar con un paquete compatible de la misma versión.'
Test-Condition (-not (Test-DefaultOptimizationCleanup ([pscustomobject]@{Kind='Device'}))) 'Los dispositivos ausentes solo se retiran con selección explícita.'
Test-Condition (Test-DefaultOptimizationCleanup ([pscustomobject]@{Kind='Alias'})) 'La optimización debe proponer cambios seguros en los nombres de red.'

$board = 'TUF GAMING Z690-PLUS WIFI D4'
$asusDevices = @(foreach ($suffix in '7AA3','7AA4') {
    $hardwareId = "PCI\VEN_8086&DEV_$suffix&SUBSYS_86941043"
    [pscustomobject]@{ Ids=@("$hardwareId&REV_11",$hardwareId); HardwareIds=@("$hardwareId&REV_11",$hardwareId); NeedsDriver=$true; Code=28 }
})
foreach ($build in 19045,26100) {
    $rows = @(Merge-DriverResults $asusDevices @() $build AMD64 $board)
    Test-Condition ($rows.Count -eq 2 -and ($rows.Source -notcontains 'Por confirmar') -and ($rows.Package.Key | Select-Object -Unique) -eq 'asus-z690-d4-chipset-101377') 'Los dos IDs de ASUS deben resolverse con el mismo paquete.'
}
Test-Condition (-not (Merge-DriverResults $asusDevices @() 19045 AMD64 'Otro modelo' | Where-Object Package)) 'El paquete ASUS requiere el modelo de placa exacto.'
$hardwareId = $asusDevices[0].HardwareIds[1]
$updateId = '1969a267-720c-4ff4-a64b-824c32cc2098'
$catalogHtml = @"
<div id="archDiv"><span>Architecture:</span> AMD64</div>
<div id="classificationDiv"><span>Classification:</span> Drivers</div>
<div id="productsDiv"><span>Products:</span> Windows 10, version 1903 and later, Servicing Drivers</div>
<div id="driverhwIDs">$hardwareId</div><div id="driverupdateIDs">...</div>
"@
$offer = ConvertFrom-CatalogDetail $catalogHtml $updateId 'Intel - System - 10.1.37.7' $hardwareId 19045
Test-Condition ($offer.Kind -eq 'CATALOG' -and $offer.Ids[0] -eq $hardwareId) 'El catálogo debe confirmar arquitectura, sistema e ID exacto.'
Test-Condition (-not (ConvertFrom-CatalogDetail $catalogHtml $updateId 'Intel - System - 10.1.37.7' $hardwareId 26100)) 'Una oferta declarada para Windows 10 se debe omitir en Windows 11.'
Test-Condition (-not (ConvertFrom-CatalogDetail $catalogHtml $updateId 'Intel - System - 10.1.37.7' "$hardwareId&REV_11" 19045)) 'Una coincidencia parcial no confirma el ID.'
$catalogRow = Merge-DriverResults @($asusDevices[0]) @($offer) 19045 AMD64 'Otro modelo'
Test-Condition ($catalogRow.Source -eq 'Catálogo Microsoft') 'Una oferta confirmada por ID debe quedar disponible después del respaldo local.'

$progress = New-PackageProgress
Set-PackageProgress $progress uno 50 'En curso'
Set-PackageProgress $progress dos 0 'En cola'
$total = Get-OverallPackageProgress @('uno','dos') $progress
Test-Condition ($total.Percent -eq 25 -and $total.Finished -eq 0) 'La barra general debe reflejar el avance de todo el lote.'
Set-PackageProgress $progress uno 50 'Error' -Settled -Failed
Set-PackageProgress $progress dos 100 'Completo' -Settled
$total = Get-OverallPackageProgress @('uno','dos') $progress
Test-Condition ($total.Percent -eq 100 -and $total.Finished -eq 2 -and $progress.Packages['uno'].Percent -eq 50) 'Un error debe terminar el intento sin indicar 100% en el paquete fallido.'
$inputStream = New-Object IO.MemoryStream(,[byte[]](1,2,3,4))
$outputStream = New-Object IO.MemoryStream
try {
    Copy-DriverStream $inputStream $outputStream 4 $progress tres 'Prueba'
    Test-Condition ($outputStream.Length -eq 4 -and $progress.Packages['tres'].Percent -eq 90) 'La transferencia debe reservar el último tramo para verificar los archivos.'
} finally {
    $inputStream.Dispose()
    $outputStream.Dispose()
}

$sleeper = (Get-Command powershell.exe -ErrorAction Stop).Source
function New-SlowLookup {
    $file = Join-Path ([IO.Path]::GetTempPath()) ('CL-test-' + [guid]::NewGuid().ToString('N') + '.json')
    $process = Start-Process -FilePath $sleeper -WindowStyle Hidden -PassThru -ArgumentList '-NoProfile -Command "Start-Sleep -Seconds 20"'
    [pscustomobject]@{ Process=$process; Path=$file; Clock=[Diagnostics.Stopwatch]::StartNew() }
}
$lookup = New-SlowLookup
Test-Condition (-not (Read-OfferLookup $lookup 75)) 'Una búsqueda activa debe devolver el control a la interfaz.'
$result = Read-OfferLookup $lookup 0
Test-Condition ($result.Warning -like '*demasiado*') 'Se debe cerrar y reportar una búsqueda excedida.'
$result = Read-OfferLookup (New-SlowLookup) 75 -Cancel
Test-Condition $result.Cancelled 'La búsqueda debe ser cancelable.'

$pnpId = 'PCI\VEN_0001&DEV_0001\CAMBIO'
$ghostId = 'PCI\VEN_0001&DEV_0001\ANTERIOR'
$newNic = [pscustomobject]@{ Name='Ethernet 3'; PnPDeviceID=$pnpId; InterfaceGuid='actual'; Status='Up' }
$oldNic = [pscustomobject]@{ Name='Ethernet'; PnPDeviceID=$ghostId; InterfaceGuid='anterior'; Status='Not Present' }
$present = @{ $pnpId=$true }
$aliases = @(Get-AliasCandidates @($newNic,$oldNic) @($newNic) $present)
Test-Condition ($aliases.Count -eq 1 -and $aliases[0].NewName -eq 'Ethernet') 'Debe proponer un nombre base retenido por un equipo ausente.'
$present[$ghostId] = $true
Test-Condition (-not (Get-AliasCandidates @($newNic,$oldNic) @($newNic) $present)) 'El alias de otro adaptador presente se debe conservar.'
$newNic.Name = 'Planta 3'
Test-Condition (-not (Get-AliasCandidates @($newNic) @($newNic) $present)) 'Los nombres personalizados se deben conservar.'
$newNic.Name = 'Wi-Fi 1'
Test-Condition ((Get-AliasCandidates @($newNic) @($newNic) $present).NewName -eq 'Wi-Fi') 'La detección debe incluir todos los sufijos numéricos positivos.'

$older = [pscustomobject]@{ Driver='oem9.inf'; OriginalFileName='C:\prueba\nic.inf'; ProviderName='Proveedor'; ClassName='Net'; Version='1.0'; BootCritical=$false }
$newer = [pscustomobject]@{ Driver='oem18.inf'; OriginalFileName='C:\prueba\nic.inf'; ProviderName='Proveedor'; ClassName='Net'; Version='2.0'; BootCritical=$false }
$past = [pscustomobject]@{ InstanceId=$ghostId }
$refs = @{ 'oem9.inf'=@{ $ghostId=$true } }
$retired = @(Get-RetiredDrivers @($older,$newer) $refs @($past))
Test-Condition ($retired.Count -eq 1 -and $retired[0].Id -eq 'oem9.inf') 'Se debe proponer la versión anterior cuando solo la usa un dispositivo ausente.'
Test-Condition (-not (Get-RetiredDrivers @($older,$newer) $refs @())) 'La retirada debe esperar hasta que no quede ninguna referencia.'
$older.BootCritical = $true
Test-Condition (-not (Get-RetiredDrivers @($older,$newer) @{} @())) 'Se deben conservar paquetes críticos.'
$older.BootCritical = $false
$refs[$newer.Driver] = @{ $pnpId=$true }
Test-Condition (-not (Get-RetiredDrivers @($older,$newer) $refs @($past) @{ $pnpId=$true })) 'Debe conservarse una versión anterior de un dispositivo presente.'
$retiredCpu = [pscustomobject]@{ InstanceId='ACPI\GENUINEINTEL\VIEJO'; Class='Processor' }
$retiredChipset = [pscustomobject]@{ InstanceId='PCI\VEN_0001&DEV_0003\VIEJO'; Class='System' }
$oldChipsetDriver = [pscustomobject]@{ Driver='oem21.inf'; OriginalFileName='C:\prueba\chipset.inf'; ProviderName='Proveedor'; ClassName='System'; Version='1.0'; BootCritical=$false }
$snapshot = [pscustomobject]@{ Present=@{}; Known=@($retiredCpu,$retiredChipset) }
Test-Condition (@(Get-DisconnectedDevices $snapshot).Count -eq 2) 'Deben detectarse chipset y procesador ausentes.'
$bindings = @{ 'oem21.inf' = @{ $retiredChipset.InstanceId=$true } }
Test-Condition (Test-RemovableDisconnectedDevice $retiredChipset @($oldChipsetDriver) $bindings) 'Un chipset desconectado con paquete OEM no crítico puede seleccionarse.'
Test-Condition (-not (Test-RemovableDisconnectedDevice $retiredCpu @($oldChipsetDriver) $bindings)) 'Las referencias de procesador deben seguir protegidas.'
Test-Condition (@(Get-DetachedDriverPackages @($oldChipsetDriver) $bindings @($retiredChipset)).Count -eq 1) 'Debe detectarse el paquete vinculado únicamente a un chipset retirado.'
$bindings[$oldChipsetDriver.Driver][$pnpId] = $true
Test-Condition (-not (Get-DetachedDriverPackages @($oldChipsetDriver) $bindings @($retiredChipset))) 'Un controlador de un dispositivo presente no debe tratarse como residuo.'
$missingFile = Join-Path ([IO.Path]::GetTempPath()) ('PointPC-absent-' + [guid]::NewGuid().ToString('N'))
$invalidPackage = [pscustomobject]@{
    Package=[pscustomobject]@{Key='invalid'; Kind='ASUSZIP'}
    Directory=$missingFile; Files=@([pscustomobject]@{Path='test.inf'; Hash='DEADBEEF'})
}
$failedInstall = Install-DriverPackages @($invalidPackage) $progress
Test-Condition ($failedInstall.Error -and $failedInstall.NeedsDownload) 'Un archivo ausente debe dirigir al usuario a descargar de nuevo el paquete.'

& $sleeper -NoProfile -STA -ExecutionPolicy Bypass -File (Join-Path $folder 'ControladoresListos.ps1') -SmokeTest
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Write-Output 'Selección, búsqueda, mantenimiento y arranque de la interfaz verificados.'
