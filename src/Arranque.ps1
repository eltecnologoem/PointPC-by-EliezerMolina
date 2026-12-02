param(
    [switch]$SoloRevision,
    [switch]$Elevado,
    [switch]$CheckStartup,
    [switch]$CheckReview,
    [string]$LauncherPath
)

$ErrorActionPreference = 'Stop'
$app = Join-Path $PSScriptRoot 'ControladoresListos.ps1'
try {
    if (-not (Test-Path -LiteralPath $app -PathType Leaf)) {
        throw 'Faltan archivos de PointPC. Extrae todo el ZIP en una carpeta y vuelve a abrir Iniciar.cmd.'
    }
    $principal = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
    $isAdministrator = $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    if ($Elevado -and -not $isAdministrator) { throw 'Windows inició PointPC sin los permisos solicitados.' }

    $notice = ''
    if (-not ($SoloRevision -or $Elevado -or $CheckStartup -or $CheckReview -or $isAdministrator)) {
        $launch = @{
            FilePath=(Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe')
            WorkingDirectory=$env:SystemRoot
            Verb='RunAs'
            ArgumentList=('-NoProfile -STA -ExecutionPolicy Bypass -File "' + $PSCommandPath + '" -Elevado')
            PassThru=$true
            Wait=$true
        }
        try {
            $process = Start-Process @launch
            if ($process.ExitCode -eq 0) { exit 0 }
            $notice = 'La sesión de administrador no pudo iniciar. Puedes revisar el equipo en esta ventana.'
        } catch {
            $notice = 'PointPC abrió en modo revisión sin permisos de administrador.'
        }
    }

    & $app -CheckStartup:$CheckStartup -CheckReview:$CheckReview -StartupNotice $notice -LauncherPath $LauncherPath
    exit 0
} catch {
    $detail = $_.Exception.Message
    $errorRecord = $_ | Out-String
    $logPath = $null
    foreach ($folder in @($env:LOCALAPPDATA, $env:TEMP)) {
        if (-not $folder) { continue }
        try {
            $logFolder = Join-Path $folder 'PointPC'
            [void](New-Item -ItemType Directory -Path $logFolder -Force)
            $logPath = Join-Path $logFolder 'Arranque.log'
            @((Get-Date -Format 'yyyy-MM-dd HH:mm:ss'), $errorRecord) | Set-Content -LiteralPath $logPath -Encoding UTF8
            break
        } catch { $logPath = $null }
    }
    $message = "PointPC no pudo abrirse.$([Environment]::NewLine)$detail"
    if ($logPath) { $message += "$([Environment]::NewLine)$([Environment]::NewLine)Registro: $logPath" }
    [Console]::Error.WriteLine($message)
    if (-not ($CheckStartup -or $CheckReview)) {
        try {
            Add-Type -AssemblyName System.Windows.Forms
            [void][Windows.Forms.MessageBox]::Show($message,'PointPC by EliezerMolina','OK','Error')
        } catch { }
    }
    exit 1
}
