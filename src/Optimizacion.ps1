function Test-OptimizationTarget($device) {
    (Test-DeviceSearchable $device) -and $device.Class -notin @('DiskDrive','HDC','SCSIAdapter','Storage','StorageVolume','Volume','Processor','Computer')
}

function Test-OptimizationOffer($entry) {
    if (-not $entry.Package -or -not (Test-OptimizationTarget $entry.Device)) { return $false }
    $device = $entry.Device
    $version = $entry.Package.Version
    if ($device.Code -eq 0) { return (Test-NewerVersion $version $device.Version) }
    if ($device.NeedsDriver -or -not $device.Version) { return $true }
    return $version -eq $device.Version -or (Test-NewerVersion $version $device.Version)
}

function Test-DefaultOptimizationCleanup($item) {
    # Disconnected devices may still be used. Removing them requires marking their rows.
    $item.Kind -eq 'Alias' -or ($item.Kind -eq 'Driver' -and $item.Detached -and -not @($item.DeviceIds | Where-Object { $_ }).Count)
}

function Start-Optimization {
    if ($script:work -or $script:lookup -or $script:exitRequested) { return }
    $script:optimization = [pscustomobject]@{ Stage='Review'; DriverRows=@(); Packages=@(); Cleanup=@(); Summary='' }
    $scope.Checked = $true
    Start-Review
}

function Start-OptimizationPlan {
    $script:optimization.Stage = 'Plan'
    Start-Task Maintain $null Results
}

function Confirm-Optimization($report) {
    $plan = $script:optimization
    $window = New-ResidueWindow -Optimization
    try {
        $window.LastSummary = $plan.Summary
        if (@(Get-PendingTerms $plan.Packages).Count) {
            $window.LastSummary = ($window.LastSummary,'Si incluyes los controladores, al optimizar aceptas sus términos.' | Where-Object { $_ }) -join ' '
        }
        Set-ResidueReport $window $report
        foreach ($row in Get-ResidueRows $window) {
            if (Test-DefaultOptimizationCleanup $row.Tag) { $row.Cells[0].Value = $true }
        }
        if ($window.Form.ShowDialog($form) -ne 'OK' -or -not $isAdministrator) {
            Complete-Optimization 'Vista previa cerrada.'
            return
        }
        [void]$window.Review.EndEdit()
        $plan.Cleanup = @(Get-ResidueRows $window -Selected | ForEach-Object { $_.Tag })
        if (-not $window.DriverOption.Checked) { $plan.Packages = @() }
    } finally { $window.Form.Dispose() }
    if ($plan.Packages.Count) {
        $plan.Stage = 'Prepare'
        $pending = @($plan.Packages | Where-Object { -not $script:prepared.ContainsKey($_.Key) })
        if ($pending.Count) { Start-Download -AcceptTerms -Packages $pending }
        else { Start-OptimizedInstallation }
    } else { Start-OptimizedCleanup }
}

function Get-OptimizationDriverAction($entry) {
    if ($entry.Device.NeedsDriver -or -not $entry.Device.Version) { return 'Instalar' }
    if ($entry.Package.Version -eq $entry.Device.Version) { return 'Reintentar' }
    return 'Actualizar'
}

function Start-OptimizedInstallation {
    $plan = $script:optimization
    $ready = @($plan.Packages | Where-Object { $script:prepared.ContainsKey($_.Key) })
    $unpreparedCount = $plan.Packages.Count - $ready.Count
    if ($unpreparedCount) { $plan.Summary = "$unpreparedCount paquetes no se pudieron preparar." }
    if ($ready.Count) {
        $plan.Stage = 'Install'
        Start-Task Install @($ready | ForEach-Object { $script:prepared[$_.Key] }) Install
    } else { Start-OptimizedCleanup }
}

function Start-OptimizedCleanup([switch]$RestartPending) {
    $plan = $script:optimization
    if ($RestartPending) {
        $note = if ($plan.Cleanup.Count) { 'Reinicia Windows y vuelve a optimizar para aplicar la limpieza pendiente.' }
                else { 'Reinicia Windows para completar la instalación.' }
        Complete-Optimization $plan.Summary $note
    } elseif ($plan.Cleanup.Count) {
        $plan.Stage = 'Cleanup'
        Start-Task Clean $plan.Cleanup Results
    } else { Complete-Optimization $plan.Summary }
}

function Complete-Optimization($summary, $note) {
    $script:optimization = $null
    $script:phase = 'Results'
    $status.Text = (@($summary,$note) | Where-Object { $_ }) -join ' '
    Sync-UI
}
