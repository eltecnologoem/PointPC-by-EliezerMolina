function Get-WorkflowAction($phase, $count, $pending, $ready = $count) {
    if ($count -eq 0) { return }
    switch ($phase) {
        Select { 'Search' }
        Results { if ($pending) { 'Download' } elseif ($ready) { 'Install' } else { 'Search' } }
    }
}

function Start-OfferLookup($folder, $catalogInput) {
    $result = Join-Path $folder ('ControladoresListos-' + [guid]::NewGuid().ToString('N') + '.json')
    $entry = Join-Path $folder 'Buscar-Ofertas.ps1'
    $info = New-Object Diagnostics.ProcessStartInfo
    $info.FileName = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    $info.Arguments = '-NoProfile -NonInteractive -ExecutionPolicy Bypass -File "' + $entry + '" -ResultPath "' + $result + '"'
    $request = $null
    if ($catalogInput) {
        $request = [IO.Path]::ChangeExtension($result,'.lookup.json')
        $catalogInput | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $request -Encoding UTF8
        $info.Arguments += ' -CatalogInput "' + $request + '"'
    }
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    try {
        [pscustomobject]@{ Process=[Diagnostics.Process]::Start($info); Path=$result; InputPath=$request; Clock=[Diagnostics.Stopwatch]::StartNew() }
    } catch {
        if ($request) { Remove-Item -LiteralPath $request -Force -ErrorAction SilentlyContinue }
        throw
    }
}

function Read-OfferLookup($lookup, $timeoutSeconds, [switch]$Cancel) {
    $exited = $lookup.Process.HasExited
    if (-not $Cancel -and -not $exited -and $lookup.Clock.Elapsed.TotalSeconds -lt $timeoutSeconds) { return }
    try {
        if (-not $exited) {
            try { $lookup.Process.Kill() }
            catch { if (-not $lookup.Process.HasExited) { throw } }
            [void]$lookup.Process.WaitForExit(500)
        }
        if ($Cancel) {
            return [pscustomobject]@{ Offers=@(); Warning='Búsqueda cancelada.'; Cancelled=$true }
        }
        if (-not $exited) {
            return [pscustomobject]@{ Offers=@(); Warning='La fuente tardó demasiado en responder.' }
        }
        if ($lookup.Process.ExitCode -ne 0 -or -not (Test-Path -LiteralPath $lookup.Path)) {
            throw 'La fuente finalizó sin entregar resultados.'
        }
        Get-Content -LiteralPath $lookup.Path -Raw -Encoding UTF8 | ConvertFrom-Json
    } finally {
        $lookup.Process.Dispose()
        if (Test-Path -LiteralPath $lookup.Path) { Remove-Item -LiteralPath $lookup.Path -Force -ErrorAction SilentlyContinue }
        if ($lookup.InputPath -and (Test-Path -LiteralPath $lookup.InputPath)) {
            Remove-Item -LiteralPath $lookup.InputPath -Force -ErrorAction SilentlyContinue
        }
    }
}
