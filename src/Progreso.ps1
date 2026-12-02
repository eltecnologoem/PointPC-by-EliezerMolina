function New-PackageProgress {
    return [hashtable]::Synchronized(@{
        Text=''
        CancelRequested=$false
        ActiveRequest=$null
        Packages=[Collections.Concurrent.ConcurrentDictionary[string,object]]::new()
    })
}

function Set-PackageProgress($progress, $key, $percent, $state, [switch]$Settled, [switch]$Failed) {
    if (-not $progress.ContainsKey('Packages')) { return }
    $progress.Packages[$key] = [pscustomobject]@{
        Percent=[Math]::Min(100,[Math]::Max(0,[int]$percent))
        State=$state
        Settled=[bool]$Settled
        Failed=[bool]$Failed
    }
}

function Get-OverallPackageProgress($keys, $progress) {
    if (-not $keys.Count) { return $null }
    $points = 0
    $finished = 0
    foreach ($key in $keys) {
        $entry = $null
        if (-not $progress.Packages.TryGetValue($key, [ref]$entry)) { continue }
        if ($entry.Settled) {
            $points += 100
            $finished++
        } else { $points += $entry.Percent }
    }
    [pscustomobject]@{ Percent=[int][Math]::Floor($points / $keys.Count); Finished=$finished; Total=$keys.Count }
}

function Copy-DriverStream($inputStream, $outputStream, $length, $progress, $key, $state) {
    $buffer = New-Object byte[] (256 * 1024)
    $written = [int64]0
    $previous = -1
    while (-not $progress.CancelRequested -and ($read = $inputStream.Read($buffer,0,$buffer.Length)) -gt 0) {
        $outputStream.Write($buffer,0,$read)
        $written += $read
        if ($length -gt 0) {
            $percent = [int][Math]::Min(90,[Math]::Floor(90 * ($written / $length)))
            if ($percent -ne $previous) {
                Set-PackageProgress $progress $key $percent $state
                $previous = $percent
            }
        }
    }
    if ($progress.CancelRequested) { throw 'La descarga se canceló.' }
    if ($length -gt 0 -and $written -ne $length) { throw 'La transferencia quedó incompleta.' }
    Set-PackageProgress $progress $key 90 'Archivo recibido'
}

function Save-OfficialPayload($package, $file, $local, $progress) {
    $inputStream = $null
    $outputStream = $null
    $response = $null
    try {
        $algorithm = if ($package.HashAlgorithm) { $package.HashAlgorithm } else { 'SHA512' }
        if ($local -and $package.Hash -and (Test-Path -LiteralPath $local -PathType Leaf) -and
            (Get-FileHash -LiteralPath $local -Algorithm $algorithm).Hash -eq $package.Hash) {
            $inputStream = [IO.File]::OpenRead($local)
            $length = $inputStream.Length
            $state = 'Copiando archivo local'
        } else {
            $uri = [uri]$package.Url
            $trustedHosts = switch ($package.Kind) {
                ASUSZIP { 'dlcdnets.asus.com' }
                CATALOG { 'download.windowsupdate.com'; 'catalog.s.download.windowsupdate.com' }
                default { 'downloadmirror.intel.com' }
            }
            if ($uri.Scheme -ne 'https' -or $uri.IdnHost -notin $trustedHosts) {
                throw 'La descarga no corresponde al servidor oficial de esta fuente.'
            }
            $request = [Net.HttpWebRequest][Net.WebRequest]::Create($uri)
            $request.AllowAutoRedirect = $false
            $windowsVersion = [Environment]::OSVersion.Version.ToString(3)
            $request.UserAgent = "Mozilla/5.0 (Windows NT $windowsVersion; Win64; x64) PowerShell/$($PSVersionTable.PSVersion)"
            $request.Timeout = 60000
            $request.ReadWriteTimeout = 60000
            $progress.ActiveRequest = $request
            if ($progress.CancelRequested) { throw 'La descarga se canceló.' }
            $response = $request.GetResponse()
            if ($response.StatusCode -ne [Net.HttpStatusCode]::OK) {
                throw "El servidor oficial devolvió el código $([int]$response.StatusCode)."
            }
            $length = $response.ContentLength
            $inputStream = $response.GetResponseStream()
            $state = if ($package.Source) { "Descargando desde $($package.Source)" } else { 'Descargando desde Intel' }
        }
        $outputStream = [IO.File]::Open($file,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
        Copy-DriverStream $inputStream $outputStream $length $progress $package.Key $state
    } finally {
        $progress.ActiveRequest = $null
        if ($outputStream) { $outputStream.Dispose() }
        if ($inputStream) { $inputStream.Dispose() }
        if ($response) { $response.Dispose() }
    }
}

function Invoke-WuaPackageDownload($downloader, $progress, $key) {
    $callback = $null
    try {
        if (-not ('PointPC.WuaCallback' -as [type])) {
            Add-Type -Path (Join-Path $PSScriptRoot 'WuaCallback.cs') -ErrorAction Stop
        }
        $callback = New-Object PointPC.WuaCallback
    } catch {
        Set-PackageProgress $progress $key 0 'Windows Update no informa el avance'
        return $downloader.Download()
    }
    try { $job = $downloader.BeginDownload($callback,$callback,0) }
    catch {
        if ($_.Exception.GetBaseException().HResult -notin @(-2147467262,-2147467263,-2147024809)) { throw }
        Set-PackageProgress $progress $key 0 'Windows Update no informa el avance'
        return $downloader.Download()
    }
    $watch = [Diagnostics.Stopwatch]::StartNew()
    try {
        $abortRequested = $false
        while (-not $job.IsCompleted) {
            if ($progress.CancelRequested -and -not $abortRequested) {
                $job.RequestAbort()
                $abortRequested = $true
            }
            if ($watch.Elapsed.TotalMinutes -ge 20) {
                $job.RequestAbort()
                throw 'Windows Update excedió el tiempo de descarga.'
            }
            try {
                $downloadProgress = $job.GetProgress()
                if ($downloadProgress) {
                    $percent = [int][Math]::Floor(0.9 * $downloadProgress.PercentComplete)
                    Set-PackageProgress $progress $key $percent 'Descargando desde Windows Update'
                }
            } catch {
                # WUA can report no progress until the job initializes.
            }
            Start-Sleep -Milliseconds 250
        }
        return $downloader.EndDownload($job)
    } finally {
        try { if ($job.IsCompleted) { $job.CleanUp() } } catch { }
        [GC]::KeepAlive($callback)
    }
}
