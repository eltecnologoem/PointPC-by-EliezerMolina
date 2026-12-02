param(
    [switch]$SmokeTest,
    [string]$PreviewPath,
    [switch]$CheckStartup,
    [switch]$CheckReview,
    [string]$StartupNotice,
    [string]$LauncherPath
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing, WindowsBase, PresentationCore
[Windows.Forms.Application]::EnableVisualStyles()

$principal = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
$isAdministrator = $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)

$motor = Join-Path $PSScriptRoot 'Motor.ps1'
$maintenanceCode = Join-Path $PSScriptRoot 'Mantenimiento.ps1'
. $motor
. (Join-Path $PSScriptRoot 'Flujo.ps1')
. (Join-Path $PSScriptRoot 'Licencias.ps1')
. (Join-Path $PSScriptRoot 'Ayuda.ps1')
. (Join-Path $PSScriptRoot 'VentanaResiduos.ps1')
. (Join-Path $PSScriptRoot 'Optimizacion.ps1')
$downloads = (Get-ItemProperty -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders' -Name '{374DE290-123F-4565-9164-39C4925E467B}' -ErrorAction SilentlyContinue).'{374DE290-123F-4565-9164-39C4925E467B}'
if (-not $downloads) { $downloads = Join-Path ([Environment]::GetFolderPath('UserProfile')) 'Downloads' }
$root = Join-Path ([Environment]::ExpandEnvironmentVariables($downloads)) 'ControladoresListos'
$localFolder = if ($LauncherPath) { Split-Path -Parent (Split-Path -Parent $LauncherPath) }
               else { Split-Path -Parent (Split-Path -Parent $PSScriptRoot) }
$progress = New-PackageProgress
$worker = [runspacefactory]::CreateRunspace()
$worker.ThreadOptions = 'ReuseThread'
$worker.Open()

$script:phase = 'Idle'
$script:work = $null
$script:lookup = $null
$script:inventory = $null
$script:prepared = @{}
$script:locked = @{}
$script:restartPending = @{}
$script:painting = $false
$script:motion = 0
$script:batchKeys = @()
$script:batchName = ''
$script:reviewChecks = 0
$script:lookupRows = @{}
$script:lookupSource = 'Windows'
$script:lookupReturnPhase = 'Select'
$script:windowsReport = $null
$script:acceptedTerms = @{}
$script:lastMaintenanceLog = $null
$script:residueWindow = $null
$script:optimization = $null
$script:exitRequested = $false
$script:onHome = $true

$background = [Drawing.Color]::FromArgb(16,16,19)
$surface = [Drawing.Color]::FromArgb(26,26,30)
$alternating = [Drawing.Color]::FromArgb(31,31,36)
$line = [Drawing.Color]::FromArgb(59,58,64)
$white = [Drawing.Color]::FromArgb(248,247,248)
$muted = [Drawing.Color]::FromArgb(185,184,194)
$red = [Drawing.Color]::FromArgb(190,23,49)
$highlight = [Drawing.Color]::FromArgb(255,98,120)
$icons = @{}
$script:controlHints = New-Object Windows.Forms.ToolTip
$script:controlHints.InitialDelay = 450
$script:controlHints.AutoPopDelay = 7000
$script:controlHints.ShowAlways = $true
[xml]$svg = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'assets\Iconos.svg') -Raw

function Get-ButtonIcon($name, [int]$pixels=18) {
    $key = "$name/$pixels"
    if ($icons.ContainsKey($key)) { return $icons[$key] }
    $glyph = $svg.SelectSingleNode("//*[local-name()='g' and @id='$name']")
    if (-not $glyph) { return }
    $visual = New-Object Windows.Media.DrawingVisual
    $drawing = $visual.RenderOpen()
    $pen = New-Object Windows.Media.Pen([Windows.Media.Brushes]::White, 2)
    $pen.StartLineCap = 'Round'; $pen.EndLineCap = 'Round'; $pen.LineJoin = 'Round'
    try {
        foreach ($path in $glyph.ChildNodes) {
            $drawing.DrawGeometry($null, $pen, [Windows.Media.Geometry]::Parse($path.d))
        }
    } finally { $drawing.Close() }
    $dpi = $pixels * 4
    $bitmap = New-Object Windows.Media.Imaging.RenderTargetBitmap($pixels,$pixels,$dpi,$dpi,[Windows.Media.PixelFormats]::Pbgra32)
    $bitmap.Render($visual)
    $encoder = New-Object Windows.Media.Imaging.PngBitmapEncoder
    $encoder.Frames.Add([Windows.Media.Imaging.BitmapFrame]::Create($bitmap))
    $stream = New-Object IO.MemoryStream
    try {
        $encoder.Save($stream)
        $stream.Position = 0
        $image = [Drawing.Image]::FromStream($stream)
        try { $icons[$key] = New-Object Drawing.Bitmap($image) } finally { $image.Dispose() }
    } finally { $stream.Dispose() }
    return $icons[$key]
}

function New-HomeAction($parent, $text, $icon, [string]$description, [string]$hint, [switch]$Primary) {
    $button = New-Button $parent $text $icon 0 0 180 $hint -Primary:$Primary
    $button.Dock = 'Fill'
    $button.Margin = [Windows.Forms.Padding]::new(0,0,14,14)
    $button.Font = New-Object Drawing.Font('Segoe UI',15,[Drawing.FontStyle]::Bold)
    $button.AccessibleName = $text
    $button.Text = ''
    $button.Image = $null
    $button.Tag = [pscustomobject]@{ Title=$text; Description=$description; Icon=(Get-ButtonIcon $icon 46); Primary=$Primary }
    $button.Add_Paint({
        param($sender,$eventArgs)
        $card = $sender.Tag
        $y = [int](($sender.ClientSize.Height - 67) / 2)
        $graphics = $eventArgs.Graphics
        $graphics.DrawImageUnscaled($card.Icon,26,$y + 7)
        $wide = [Math]::Max(0,$sender.ClientSize.Width - 112)
        $headline = [Drawing.Rectangle]::new(92,$y,$wide,29)
        $caption = [Drawing.Rectangle]::new(92,$y+33,$wide,44)
        $captionColor = if ($card.Primary) { $white } else { $muted }
        [Windows.Forms.TextRenderer]::DrawText($graphics,$card.Title,$sender.Font,$headline,$white,
            [Windows.Forms.TextFormatFlags]'NoPadding,SingleLine,EndEllipsis')
        [Windows.Forms.TextRenderer]::DrawText($graphics,$card.Description,$form.Font,$caption,$captionColor,
            [Windows.Forms.TextFormatFlags]'NoPadding,WordBreak')
    })
    return $button
}

function New-BrandProgress($parent, $x, $y, $width, $height) {
    $rail = New-Object Windows.Forms.Panel
    $rail.SetBounds($x,$y,$width,$height)
    $rail.BackColor = $line
    $rail.Anchor = 'Bottom,Left,Right'
    $rail.Visible = $false
    $fill = New-Object Windows.Forms.Panel
    $fill.Height = $height
    $fill.Width = 0
    $fill.BackColor = $highlight
    $rail.Controls.Add($fill)
    $parent.Controls.Add($rail)
    [pscustomobject]@{ Rail=$rail; Fill=$fill }
}

function Render-BrandProgress($bar, [int]$position, [switch]$Moving) {
    $width = $bar.Rail.ClientSize.Width
    if ($Moving) {
        $bar.Fill.Width = [Math]::Min($width,120)
        $bar.Fill.Left = [int](($width - $bar.Fill.Width) * (1 - [Math]::Abs($position - 100) / 100))
    } else {
        $bar.Fill.Left = 0
        $bar.Fill.Width = [int]($width * $position / 100)
    }
}

function New-Label($parent, $text, $x, $y, $width, $height) {
    $label = New-Object Windows.Forms.Label
    $label.Text = $text
    $label.SetBounds($x,$y,$width,$height)
    $parent.Controls.Add($label)
    return $label
}

function Set-ControlHint($control, [string]$hint) {
    if ($control.AccessibleDescription -eq $hint) { return }
    if (-not $control.AccessibleDescription) {
        $control.Add_Disposed({
            param($sender,$eventArgs)
            $script:controlHints.SetToolTip($sender,'')
        })
    }
    $control.AccessibleDescription = $hint
    $script:controlHints.SetToolTip($control,$hint)
}

function Enable-DisabledButtonHints($window) {
    $window.Add_MouseMove({
        param($sender,$eventArgs)
        $target = $sender.GetChildAtPoint($eventArgs.Location,[Windows.Forms.GetChildAtPointSkip]::Invisible)
        if ($target -and -not $target.Enabled -and $target.AccessibleDescription) {
            if ($script:disabledHint -ne $target) {
                $script:disabledHint = $target
                $script:controlHints.Show($target.AccessibleDescription,$sender,$eventArgs.X + 12,$eventArgs.Y + 18,7000)
            }
        } elseif ($script:disabledHint) {
            $script:controlHints.Hide($sender)
            $script:disabledHint = $null
        }
    })
    $window.Add_MouseLeave({
        param($sender,$eventArgs)
        if ($script:disabledHint) {
            $script:controlHints.Hide($sender)
            $script:disabledHint = $null
        }
    })
}

function New-Button($parent, $text, $icon, $x, $y, $width, [string]$hint, [switch]$Primary) {
    $button = New-Object Windows.Forms.Button
    $button.Text = $text
    $button.SetBounds($x,$y,$width,40)
    $button.FlatStyle = 'Flat'
    $button.ForeColor = $white
    $button.BackColor = $surface
    $button.FlatAppearance.BorderColor = $line
    $button.FlatAppearance.MouseOverBackColor = $alternating
    $button.Image = Get-ButtonIcon $icon
    $button.TextImageRelation = 'ImageBeforeText'
    $button.ImageAlign = 'MiddleCenter'
    if ($Primary) {
        $button.BackColor = $red
        $button.FlatAppearance.BorderSize = 0
        $button.FlatAppearance.MouseOverBackColor = [Drawing.Color]::FromArgb(211,39,63)
    }
    $button.Add_Paint({
        param($sender,$eventArgs)
        if ($sender.Enabled) { return }
        $fill = [Drawing.Color]::FromArgb(32,32,37)
        $eventArgs.Graphics.Clear($fill)
        [Windows.Forms.TextRenderer]::DrawText($eventArgs.Graphics,$sender.Text,$sender.Font,$sender.ClientRectangle,
            [Drawing.Color]::FromArgb(165,164,175),[Windows.Forms.TextFormatFlags]'HorizontalCenter,VerticalCenter')
    })
    $parent.Controls.Add($button)
    Set-ControlHint $button $hint
    return $button
}

function New-Grid($parent, $x, $y, $width, $height, $columns) {
    $view = New-Object Windows.Forms.DataGridView
    $view.SetBounds($x,$y,$width,$height)
    $view.Anchor = 'Top,Bottom,Left,Right'
    $view.BackgroundColor = $surface
    $view.GridColor = $line
    $view.BorderStyle = 'FixedSingle'
    $view.EnableHeadersVisualStyles = $false
    $view.ColumnHeadersDefaultCellStyle.BackColor = $alternating
    $view.ColumnHeadersDefaultCellStyle.ForeColor = $white
    $view.DefaultCellStyle.BackColor = $surface
    $view.DefaultCellStyle.ForeColor = $white
    $view.DefaultCellStyle.SelectionBackColor = [Drawing.Color]::FromArgb(94,26,41)
    $view.DefaultCellStyle.SelectionForeColor = $white
    $view.AlternatingRowsDefaultCellStyle.BackColor = $alternating
    $view.ColumnHeadersHeight = 37
    $view.RowTemplate.Height = 32
    $view.AllowUserToAddRows = $false
    $view.AllowUserToDeleteRows = $false
    $view.AllowUserToResizeRows = $false
    $view.RowHeadersVisible = $false
    $view.AutoSizeColumnsMode = 'Fill'
    $view.SelectionMode = 'FullRowSelect'
    $view.MultiSelect = $false
    $check = New-Object Windows.Forms.DataGridViewCheckBoxColumn
    $check.Name = 'Elegir'; $check.HeaderText = '✓'; $check.FillWeight = 27; $check.MinimumWidth = 38
    [void]$view.Columns.Add($check)
    foreach ($header in $columns.Keys) {
        $index = $view.Columns.Add($header,$header)
        $view.Columns[$index].FillWeight = $columns[$header]
        $view.Columns[$index].ReadOnly = $true
        $view.Columns[$index].SortMode = 'NotSortable'
    }
    $view.Add_CurrentCellDirtyStateChanged({
        param($sender,$eventArgs)
        if ($sender.IsCurrentCellDirty -and $sender.CurrentCell.ColumnIndex -eq 0) {
            [void]$sender.CommitEdit([Windows.Forms.DataGridViewDataErrorContexts]::Commit)
        }
    })
    $parent.Controls.Add($view)
    return $view
}

$form = New-Object Windows.Forms.Form
$form.Text = 'PointPC by EliezerMolina'
$form.StartPosition = 'CenterScreen'
$form.ClientSize = New-Object Drawing.Size(1100,730)
$form.MinimumSize = New-Object Drawing.Size(890,640)
$form.Font = New-Object Drawing.Font('Segoe UI',10)
$form.BackColor = $background
$form.ForeColor = $white
$form.AutoScaleMode = 'Dpi'
$form.KeyPreview = $true
Enable-DisabledButtonHints $form

$title = New-Label $form 'PointPC by EliezerMolina' 22 26 630 55
$title.Font = New-Object Drawing.Font('Segoe UI',32,[Drawing.FontStyle]::Bold)
$description = New-Label $form 'Encuentra e instala los controladores que le faltan a tu PC' 27 91 650 23
$description.ForeColor = $muted
$description.Anchor = 'Top,Left,Right'
$brandUrl = 'https://eliezermolina.org/recursos/point-pc'
$brandLogo = New-Object Windows.Forms.PictureBox
$brandLogo.SetBounds(903,19,172,60)
$brandLogo.Anchor = 'Top,Right'
$brandLogo.SizeMode = 'Zoom'
$logoFile = [Drawing.Image]::FromFile((Join-Path $PSScriptRoot 'assets\Logo-Eliezer-Molina.png'))
try { $brandLogo.Image = New-Object Drawing.Bitmap($logoFile) }
finally { $logoFile.Dispose() }
$brandLogo.Cursor = [Windows.Forms.Cursors]::Hand
$brandLogo.AccessibleName = 'Eliezer Molina · El Tecnólogo'
Set-ControlHint $brandLogo 'Abre la página oficial de PointPC.'
$brandLogo.Add_Click({ Start-Process $brandUrl })
$form.Controls.Add($brandLogo)
$site = New-Object Windows.Forms.LinkLabel
$site.Text = 'eliezermolina.org ↗'
$site.SetBounds(903,86,172,25)
$site.Anchor = 'Top,Right'
$site.TextAlign = 'TopRight'
$site.LinkColor = $highlight
$site.ActiveLinkColor = $white
$site.VisitedLinkColor = $highlight
Set-ControlHint $site 'Abre el sitio oficial de PointPC en tu navegador.'
$site.Add_LinkClicked({ Start-Process $brandUrl })
$form.Controls.Add($site)
$helpButton = New-Button $form 'Ayuda' help 792 76 96 'Abre la guía de PointPC. También puedes pulsar F1.'
$helpButton.Anchor = 'Top,Right'
$helpButton.Height = 35
$exitButton = New-Button $form 'Salir' exit 689 76 95 'Cierra PointPC y termina las operaciones en curso de forma segura.'
$exitButton.Anchor = 'Top,Right'
$exitButton.Height = 35

$stageNames = @('1  Revisar equipo','2  Buscar en línea','3  Descargar','4  Instalar')
$stageWidth = [int][Math]::Floor(($form.ClientSize.Width - 74) / 4)
$stages = @(for ($i = 0; $i -lt $stageNames.Count; $i++) {
    $step = New-Label $form $stageNames[$i] (25 + $i * ($stageWidth + 8)) 132 $stageWidth 32
    $step.TextAlign = 'MiddleCenter'
    $step
})

$all = New-Object Windows.Forms.CheckBox
$all.Text = 'Seleccionar todo'
$all.ThreeState = $true
$all.AutoCheck = $false
$all.SetBounds(26,174,148,38)
Set-ControlHint $all 'Marca o desmarca todas las filas disponibles.'
$form.Controls.Add($all)
$missing = New-Button $form 'Solo faltantes' select 177 175 147 'Marca los dispositivos que carecen de controlador.'
$scope = New-Object Windows.Forms.CheckBox
$scope.Text = 'Incluir instalados'
$scope.SetBounds(342,174,150,38)
Set-ControlHint $scope 'Muestra los dispositivos que ya tienen controlador para buscar actualizaciones.'
$form.Controls.Add($scope)
$automatic = New-Object Windows.Forms.CheckBox
$automatic.Text = 'Preparar automáticamente'
$automatic.Checked = $isAdministrator
$automatic.SetBounds(521,174,230,38)
Set-ControlHint $automatic 'Busca y prepara las descargas al revisar el equipo. Tú autorizas la instalación.'
$form.Controls.Add($automatic)
$countLabel = New-Label $form '' 973 185 102 23
$countLabel.TextAlign = 'TopRight'
$countLabel.ForeColor = $muted
$countLabel.Anchor = 'Top,Right'

$grid = New-Grid $form 25 224 1051 308 ([ordered]@{ Dispositivo=221; Estado=188; Instalada=83; Disponible=96; Fuente=89; Avance=80 })
$grid.Columns['Avance'].MinimumWidth = 70
$grid.Add_CellPainting({
    param($sender,$eventArgs)
    if ($eventArgs.RowIndex -lt 0 -or $eventArgs.ColumnIndex -ne $grid.Columns['Avance'].Index -or
        $null -eq $eventArgs.Value -or $eventArgs.Value -eq '') { return }
    $eventArgs.PaintBackground($eventArgs.ClipBounds,$true)
    $bounds = $eventArgs.CellBounds
    $width = [Math]::Max(0,$bounds.Width - 20)
    $fill = [Math]::Max(0,[int]($width * [int]$eventArgs.Value / 100))
    $railBrush = New-Object Drawing.SolidBrush($line)
    try { $eventArgs.Graphics.FillRectangle($railBrush,$bounds.Left + 10,$bounds.Bottom - 7,$width,3) }
    finally { $railBrush.Dispose() }
    $brush = New-Object Drawing.SolidBrush($highlight)
    try { $eventArgs.Graphics.FillRectangle($brush,$bounds.Left + 10,$bounds.Bottom - 7,$fill,3) }
    finally { $brush.Dispose() }
    $textBounds = [Drawing.Rectangle]::new($bounds.Left,$bounds.Top,$bounds.Width,$bounds.Height - 5)
    [Windows.Forms.TextRenderer]::DrawText($eventArgs.Graphics,"$($eventArgs.Value)%",$grid.Font,$textBounds,$white,
        [Windows.Forms.TextFormatFlags]'HorizontalCenter,VerticalCenter')
    $eventArgs.Handled = $true
})
$emptyTitle = New-Label $form 'Empieza con una revisión' 50 326 1000 34
$emptyTitle.Font = New-Object Drawing.Font('Segoe UI',17,[Drawing.FontStyle]::Bold)
$emptyTitle.TextAlign = 'MiddleCenter'
$emptyTitle.BackColor = $surface
$emptyTitle.Anchor = 'Top,Left,Right'
$emptyBody = New-Label $form 'Verás los dispositivos que necesitan un controlador.' 50 365 1000 33
$emptyBody.ForeColor = $muted
$emptyBody.BackColor = $surface
$emptyBody.TextAlign = 'MiddleCenter'
$emptyBody.Anchor = 'Top,Left,Right'
$emptyTitle.BringToFront()
$emptyBody.BringToFront()
$guidance = New-Label $form '' 26 537 1049 38
$guidance.ForeColor = $muted
$guidance.Anchor = 'Bottom,Left,Right'
$overall = New-Label $form '' 26 581 1050 23
$overall.ForeColor = $white
$overall.Anchor = 'Bottom,Left,Right'
$overall.Visible = $false
$mainBar = New-BrandProgress $form 25 606 1051 5
$track = $mainBar.Rail
$initialStatus = if ($StartupNotice) { $StartupNotice }
                 elseif (-not $isAdministrator) { 'Modo revisión. Concede el permiso de administrador para aplicar cambios.' }
$status = New-Label $form $initialStatus 26 621 1049 40
$status.ForeColor = $muted
$status.Anchor = 'Bottom,Left,Right'
$backHome = New-Button $form 'Inicio' home 25 675 105 'Vuelve al menú de acciones de PointPC.'
$open = New-Button $form 'Descargas' folder 140 675 114 'Abre la carpeta de controladores, huellas e informes.'
$details = New-Button $form 'Herramientas' link 264 675 128 'Muestra fuentes oficiales, opciones de recuperación y verificación.'
$script:cancelLookupButton = New-Button $form 'Cancelar búsqueda' stop 640 675 177 'Detiene la búsqueda y conserva los dispositivos seleccionados.'
$script:cancelLookupButton.Anchor = 'Bottom,Right'
$script:cancelLookupButton.Visible = $false
$primary = New-Button $form 'Revisar equipo' scan 832 675 244 'Detecta los dispositivos y lee el estado de sus controladores.' -Primary
$primary.Anchor = 'Bottom,Right'
$retry = New-Button $form 'Volver a revisar' scan 402 675 155 'Actualiza el inventario y comprueba si persisten los errores.'
foreach ($button in @($details,$backHome,$open,$retry)) { $button.Anchor = 'Bottom,Left' }
$retry.Visible = $false
$sources = New-Object Windows.Forms.ContextMenuStrip
$sources.ShowItemToolTips = $true
$deviceSource = $sources.Items.Add('Consultar el dispositivo seleccionado')
$vendorSource = $sources.Items.Add('Abrir el soporte del fabricante')
$copyIds = $sources.Items.Add('Copiar IDs de hardware')
$termsSource = $sources.Items.Add('Leer términos de los controladores')
$rollbackSource = $sources.Items.Add('Volver al controlador anterior')
$managerSource = $sources.Items.Add('Abrir Administrador de dispositivos')
$trustSource = $sources.Items.Add('Comprobar el origen de PointPC')
$maintenanceLogSource = $sources.Items.Add('Ver el último informe de residuos')
$deviceSource.ToolTipText = 'Abre la ficha oficial del controlador o busca el ID en Microsoft.'
$vendorSource.ToolTipText = 'Abre el soporte oficial del fabricante de tu equipo.'
$copyIds.ToolTipText = 'Copia al portapapeles los identificadores de hardware de la fila.'
$termsSource.ToolTipText = 'Muestra los términos completos o los enlaces oficiales del proveedor.'
$rollbackSource.ToolTipText = 'Pide a Windows que recupere el controlador anterior del dispositivo.'
$managerSource.ToolTipText = 'Abre la herramienta de Windows para consultar el estado de los dispositivos.'
$trustSource.ToolTipText = 'Comprueba la firma del EXE y ofrece abrir el sitio oficial.'
$maintenanceLogSource.ToolTipText = 'Abre el informe de la última limpieza de esta sesión.'
$homeMenu = New-Object Windows.Forms.TableLayoutPanel
$homeMenu.SetBounds(25,188,1065,354)
$homeMenu.Anchor = 'Top,Bottom,Left,Right'
$homeMenu.ColumnCount = 2
$homeMenu.RowCount = 2
$homeMenu.GrowStyle = 'FixedSize'
for ($i=0; $i -lt 2; $i++) {
    [void]$homeMenu.ColumnStyles.Add([Windows.Forms.ColumnStyle]::new('Percent',50))
    [void]$homeMenu.RowStyles.Add([Windows.Forms.RowStyle]::new('Percent',50))
}
$form.Controls.Add($homeMenu)
$optimizeCard = New-HomeAction $homeMenu 'Optimizar' optimize 'Revisa controladores, residuos y nombres de red en un solo paso.' 'Muestra un plan de cambios para revisar antes de aplicarlo.' -Primary
$reviewCard = New-HomeAction $homeMenu 'Revisar controladores' scan 'Detecta problemas y elige qué controladores instalar.' 'Consulta los dispositivos, sus versiones y las opciones de recuperación.'
$residueCard = New-HomeAction $homeMenu 'Buscar residuos' clean 'Encuentra restos de hardware y nombres de red con sufijos.' 'Detecta dispositivos ausentes, paquetes sin uso y nombres como Wi-Fi 2.'
$manualCard = New-HomeAction $homeMenu 'Manual de uso' help 'Consulta la guía de PointPC, incluso sin Internet.' 'Abre la guía integrada. También puedes pulsar F1.'
$homeHeading = New-Label $form '¿Qué quieres hacer?' 25 132 810 43
$homeHeading.Font = New-Object Drawing.Font('Segoe UI',22,[Drawing.FontStyle]::Bold)
$homeMenu.BringToFront()
$form.Add_SizeChanged({
    $width = [int][Math]::Floor(($form.ClientSize.Width - 74) / 4)
    for ($i=0; $i -lt $stages.Count; $i++) {
        $stages[$i].Left = 25 + $i * ($width + 8)
        $stages[$i].Width = $width
    }
})

function Get-PickedRows {
    $grid.Rows | Where-Object { $_.Tag -and -not $_.Cells[0].ReadOnly -and $_.Cells[0].Value -eq $true }
}

function Get-PickedPackages {
    @(Get-PickedRows | ForEach-Object { $_.Tag.Package } | Where-Object { $_ } | Sort-Object Key -Unique)
}

function Get-PendingTerms($packages) {
    foreach ($package in $packages) {
        $key = Get-DriverTermsKey $package
        if ($key -and -not $script:acceptedTerms.ContainsKey($key)) { $package }
    }
}

function Sync-UI {
    if ($script:painting) { return }
    $busy = [bool]($script:work -or $script:lookup -or $script:exitRequested)
    $selectable = @($grid.Rows | Where-Object { $_.Tag -and -not $_.Cells[0].ReadOnly })
    $picked = @(Get-PickedRows)
    $selectedPackages = @(Get-PickedPackages)
    $pending = @($selectedPackages | Where-Object { -not $script:prepared.ContainsKey($_.Key) })
    $terms = @(Get-PendingTerms $pending)
    $device = $grid.CurrentRow.Tag.Device
    $guidance.Text = if ($terms.Count -and -not $busy -and $script:phase -eq 'Results') {
        $providers = @($terms | ForEach-Object {
            if ($_.Kind -eq 'WU') { 'Windows Update' } elseif ($_.Kind -eq 'ASUSZIP') { 'ASUS' } else { 'Intel' }
        } | Select-Object -Unique)
        "Al pulsar «Aceptar y descargar» aceptas los términos de $($providers -join ', '). Puedes leerlos en Herramientas."
    } elseif ($device -and $device.Code -and -not $busy) { Get-DeviceAdvice $device } else { '' }
    $action = Get-WorkflowAction $script:phase $picked.Count $pending.Count ($selectedPackages.Count - $pending.Count)
    $countLabel.Text = if ($picked.Count -eq 1) { '1 seleccionado' }
                       elseif ($picked.Count) { "$($picked.Count) seleccionados" } else { '' }
    $all.CheckState = if (-not $picked.Count) { 'Unchecked' } elseif ($picked.Count -eq $selectable.Count) { 'Checked' } else { 'Indeterminate' }
    $all.Enabled = -not $busy -and $selectable.Count -gt 0
    $missing.Enabled = $all.Enabled
    $scope.Enabled = -not $busy -and $script:phase -in @('Idle','Select','Results')
    $automatic.Enabled = -not $busy
    $grid.Enabled = -not $busy
    $backHome.Enabled = -not $busy
    $deviceSource.Enabled = -not $busy -and $grid.CurrentRow -and
        ($grid.CurrentRow.Tag.Package.Page -or $grid.CurrentRow.Tag.Device.Ids.Count)
    $copyIds.Enabled = -not $busy -and [bool]$grid.CurrentRow.Tag.Device.HardwareIds.Count
    $vendorSource.Enabled = -not $busy -and [bool]$script:inventory.Vendor
    $termsSource.Enabled = -not $busy -and $terms.Count -gt 0
    $maintenanceLogSource.Enabled = -not $busy -and [bool]$script:lastMaintenanceLog
    $rollbackSource.Enabled = -not $busy -and (Test-DriverRollbackDevice $device)
    $details.Enabled = -not $busy
    $details.Visible = -not $script:lookup
    $script:cancelLookupButton.Visible = [bool]$script:lookup
    $track.Visible = $busy -or $script:batchKeys.Count -gt 0
    $overall.Visible = $script:batchKeys.Count -gt 0
    $emptyTitle.Visible = $grid.Rows.Count -eq 0
    $emptyBody.Visible = $emptyTitle.Visible
    if ($emptyTitle.Visible) {
        $emptyTitle.Text = switch ($script:phase) {
            Idle { 'Empieza con una revisión' }
            Review { 'Revisando el equipo…' }
            default { 'No hay controladores faltantes' }
        }
        $emptyBody.Text = switch ($script:phase) {
            Idle { 'Verás los dispositivos que necesitan un controlador.' }
            Review { 'PointPC está leyendo los dispositivos de Windows.' }
            default { 'Si quieres buscar actualizaciones, marca «Incluir instalados».' }
        }
    }
    $retry.Visible = $script:phase -ne 'Idle' -and -not $busy
    $stage = switch ($script:phase) {
        Idle { 0 } Review { 0 } Select { 0 } Search { 1 } Download { 2 } Install { 3 }
        Results {
            if ($action -eq 'Install' -or $script:locked.Count) { 3 }
            elseif ($action -eq 'Download') { 2 }
            else { 1 }
        }
    }
    $labels = $stageNames
    if ($script:optimization) {
        $labels = @('1  Revisar','2  Preparar cambios','3  Instalar','4  Limpiar')
        $stage = switch ($script:optimization.Stage) { Review { 0 } Install { 2 } Cleanup { 3 } default { 1 } }
    }
    for ($i = 0; $i -lt $stages.Count; $i++) {
        $stages[$i].Text = $labels[$i]
        $stages[$i].Visible = -not $script:onHome
        $stages[$i].BackColor = if ($i -eq $stage) { $red } else { $surface }
        $stages[$i].ForeColor = if ($i -le $stage) { $white } else { $muted }
    }
    $primary.Enabled = -not $busy -and ($script:phase -eq 'Idle' -or $action)
    $buttonState = switch ($script:phase) {
        Idle { @('Revisar equipo','scan','Detecta los dispositivos y lee el estado de sus controladores.') }
        Review { @('Revisando…','scan','PointPC está leyendo los dispositivos de Windows.') }
        Select { @('Buscar en línea','search','Busca controladores para los dispositivos marcados.') }
        Search { @('Buscando…','search','PointPC está consultando fuentes oficiales.') }
        Download { @('Descargando…','download','PointPC está guardando y verificando los paquetes elegidos.') }
        Install { @('Instalando…','install','PointPC está aplicando los controladores y comprobando el resultado.') }
        Results {
            if ($action -eq 'Install') {
                if ($picked.Tag.Recovery -contains 'Install') { @('Reintentar instalación','install','Vuelve a aplicar los paquetes marcados que necesitan otro intento.') }
                else { @('Autorizar instalación','install','Aplica los paquetes verificados y comprueba el estado de los dispositivos.') }
            }
            elseif ($action -eq 'Download') {
                if ($terms.Count) { @('Aceptar y descargar','download','Acepta los términos indicados y descarga los paquetes marcados.') }
                elseif ($picked.Tag.Recovery -contains 'Download') { @('Reintentar descarga','download','Vuelve a descargar y verificar los paquetes marcados.') }
                else { @('Descargar selección','download','Guarda y verifica los paquetes marcados en Descargas.') }
            }
            else { @('Buscar selección','search','Consulta otra vez los dispositivos marcados que siguen sin paquete.') }
        }
    }
    $primary.Text = $buttonState[0]
    $primary.Image = Get-ButtonIcon $buttonState[1]
    Set-ControlHint $primary $buttonState[2]
    $homeMenu.Visible = $homeHeading.Visible = $script:onHome
    $helpButton.Visible = -not $script:onHome
    $exitButton.Left = $helpButton.Left - $(if ($script:onHome) { 0 } else { 103 })
    foreach ($control in $all,$missing,$scope,$automatic,$countLabel,$grid,$guidance,$backHome,$open,$primary) {
        $control.Visible = -not $script:onHome
    }
    if ($script:onHome) {
        foreach ($control in $emptyTitle,$emptyBody,$track,$overall,$details,$retry,$script:cancelLookupButton) { $control.Visible = $false }
    }
    $exitButton.Enabled = -not $script:exitRequested
}

function Set-Selection($mode) {
    $script:painting = $true
    try {
        foreach ($row in $grid.Rows) {
            if ($row.Tag -and -not $row.Cells[0].ReadOnly) {
                $row.Cells[0].Value = $mode -eq 'All' -or ($mode -eq 'Missing' -and $row.Tag.Device.NeedsDriver) -or
                    ($mode -eq 'Optimize' -and (Test-OptimizationTarget $row.Tag.Device))
            }
        }
    } finally { $script:painting = $false }
    Sync-UI
}

function Add-DriverRow($entry, $checked, $enabled) {
    $version = if ($entry.Device.Version) { $entry.Device.Version } else { '—' }
    $percent = if ($entry.Package -and $script:prepared.ContainsKey($entry.Package.Key)) { 100 } else { $null }
    $index = $grid.Rows.Add([bool]$checked,$entry.Device.Name,$entry.State,$version,$entry.Available,$entry.Source,$percent)
    $row = $grid.Rows[$index]
    $row.Tag = $entry
    $row.Cells[0].ReadOnly = -not $enabled
    $row.Cells[1].ToolTipText = $entry.Device.Ids -join [Environment]::NewLine
    $row.Cells[2].ToolTipText = Get-DeviceAdvice $entry.Device
    if (-not $enabled) { $row.DefaultCellStyle.ForeColor = $muted }
}

function Update-DriverRows([switch]$PreserveSelection) {
    $previous = @{}
    if ($PreserveSelection) {
        foreach ($row in $grid.Rows) { $previous[$row.Tag.Device.Instance] = [bool]$row.Cells[0].Value }
    }
    $script:painting = $true
    try {
        $grid.Rows.Clear()
        foreach ($d in @($script:inventory.Devices | Sort-Object @{Expression={ if ($_.NeedsDriver) { 0 } elseif ($_.Code -notin @(0,22)) { 1 } elseif ($_.Code -eq 22) { 2 } else { 3 } }}, Name)) {
            $rowInfo = $script:lookupRows[$d.Instance]
            if ($d.Code -eq 0 -and -not $scope.Checked -and -not $rowInfo.Verified) { continue }
            $allowed = Test-DeviceSearchable $d
            if (-not $rowInfo) {
                $state = if ($d.Code) { Get-DeviceState $d $null } else { 'Instalado' }
                $rowInfo = [pscustomobject]@{ Device=$d; State=$state; Available=$(if ($allowed) { 'Por consultar' } else { '—' }); Source='—' }
            }
            $isLocked = $script:locked.ContainsKey($d.Instance) -or $script:restartPending.ContainsKey($d.Instance)
            $checked = if ($previous.ContainsKey($d.Instance)) { $previous[$d.Instance] } else { $d.Code -notin @(0,22) }
            Add-DriverRow $rowInfo ($checked -and $allowed -and -not $isLocked) ($allowed -and -not $isLocked)
        }
    } finally { $script:painting = $false }
}

function Show-Inventory([switch]$PreserveSelection) {
    $script:phase = 'Select'
    Update-DriverRows -PreserveSelection:$PreserveSelection
    $status.Text = if (-not $grid.Rows.Count) {
        'No se encontraron faltantes. Marca «Incluir instalados» si quieres elegir dispositivos para actualizar.'
    } elseif (@(Get-PickedRows).Count) { 'Los dispositivos con errores están marcados. Ajusta la selección o pulsa «Buscar en línea».' }
    else { 'Marca los dispositivos que quieres consultar. Con la selección vacía no se realizará ninguna búsqueda.' }
    Sync-UI
}

function Start-Lookup {
    if ($script:work -or $script:lookup -or $script:phase -notin @('Select','Results')) { return }
    $devices = @(Get-PickedRows | Where-Object { $script:phase -eq 'Select' -or -not $_.Tag.Package } | ForEach-Object { $_.Tag.Device })
    if (-not $devices.Count) { return }
    $script:searchTargets = $devices
    $script:lookupReturnPhase = $script:phase
    $script:lookupSource = 'Windows'
    $script:windowsReport = $null
    try {
        $script:lookup = Start-OfferLookup $PSScriptRoot
        $script:phase = 'Search'
        $status.Text = 'Consultando Windows Update. Puedes cancelar y conservar la selección.'
    } catch {
        $status.Text = $_.Exception.Message
        if ($script:optimization) { Start-OptimizationPlan }
    }
    Sync-UI
}

function Show-LookupResults($report) {
    $script:phase = 'Results'
    $rows = @(Merge-DriverResults $script:searchTargets @($report.Offers | Where-Object { $_ }) $script:inventory.Build $script:inventory.Architecture $script:inventory.Board)
    foreach ($r in $rows) {
        if ($r.Package -and $script:prepared.ContainsKey($r.Package.Key)) { $r.State = 'Listo para instalar' }
        $script:lookupRows[$r.Device.Instance] = $r
    }
    Update-DriverRows -PreserveSelection
    $ready = @(Get-PickedPackages).Count
    $unresolved = @($rows | Where-Object { -not $_.Package }).Count
    $readyText = if ($ready -eq 1) { '1 paquete disponible' } else { "$ready paquetes disponibles" }
    $unresolvedText = if ($unresolved -eq 1) { '1 dispositivo por confirmar' } else { "$unresolved dispositivos por confirmar" }
    $status.Text = "$readyText · $unresolvedText. Puedes volver a seleccionar o consultar sus fuentes."
    if ($report.Warning) { $status.Text += " $($report.Warning)" }
    Sync-UI
    if ($script:optimization) {
        $script:optimization.DriverRows = @(Get-PickedRows | ForEach-Object { $_.Tag } | Where-Object { Test-OptimizationOffer $_ })
        $script:optimization.Packages = @($script:optimization.DriverRows | ForEach-Object Package | Sort-Object Key -Unique)
        $script:optimization.Summary = $report.Warning
        Start-OptimizationPlan
    } elseif ($ready -and $automatic.Checked) { Start-Download }
}

function Finish-Lookup([switch]$CancelSearch) {
    $lookup = $script:lookup
    if (-not $lookup) { return }
    $report = try { Read-OfferLookup $lookup 75 -Cancel:$CancelSearch }
              catch { [pscustomobject]@{ Offers=@(); Warning='La consulta a la fuente no se completó.' } }
    if (-not $report) { return }
    $script:lookup = $null
    if ($CancelSearch -or $report.Cancelled) {
        $script:optimization = $null
        $script:phase = $script:lookupReturnPhase
        $status.Text = 'Búsqueda cancelada. La selección se conserva.'
        Sync-UI
        return
    }
    if ($script:lookupSource -eq 'Windows') {
        $script:windowsReport = $report
        $unmatched = @(Merge-DriverResults $script:searchTargets @($report.Offers) $script:inventory.Build $script:inventory.Architecture $script:inventory.Board |
            Where-Object { -not $_.Package -and @(Get-QualifiedCatalogIds $_.Device).Count } |
            ForEach-Object { [pscustomobject]@{ HardwareIds=$_.Device.HardwareIds } })
        if ($unmatched.Count -and $script:inventory.Architecture -eq 'AMD64') {
            try {
                $catalogRequest = [pscustomobject]@{Devices=$unmatched; Build=$script:inventory.Build; Architecture=$script:inventory.Architecture}
                $script:lookup = Start-OfferLookup $PSScriptRoot $catalogRequest
                $script:lookupSource = 'Catalog'
                $status.Text = 'Buscando por ID de hardware en el Catálogo de Microsoft…'
                Sync-UI
                return
            } catch { $report.Warning = 'El Catálogo de Microsoft no está disponible.' }
        } elseif ($report.Warning) { $report.Warning = 'Windows Update no respondió. Se muestran las coincidencias verificadas disponibles.' }
    } else {
        $offers = @($script:windowsReport.Offers) + @($report.Offers)
        $warning = if ($report.Warning) { 'La consulta por ID al Catálogo de Microsoft no se completó.' }
                   elseif ($script:windowsReport.Warning) { 'Windows Update no respondió.' }
        $report = [pscustomobject]@{ Offers=$offers; Warning=$warning }
    }
    try { Show-LookupResults $report }
    catch {
        $detail = $_.Exception.Message
        $script:optimization = $null
        Show-Inventory
        $status.Text = "No se pudieron mostrar los resultados. Puedes volver a buscar. $detail"
    }
}

function Start-Task($operation, $payload, $phase) {
    if ($script:work -or $script:lookup -or $script:exitRequested) { return }
    if (-not $isAdministrator -and $operation -in @('Install','Clean','Rollback')) {
        $status.Text = 'Para aplicar cambios, vuelve a abrir PointPC.exe y acepta el permiso inicial de Windows.'
        return
    }
    $progress.Text = 'Preparando…'
    if ($operation -ne 'Smoke') {
        $progress.Packages.Clear()
        $script:batchKeys = @(switch ($operation) {
            Download { $payload.Key }
            Install { $payload.Package.Key }
        })
        $script:batchName = switch ($operation) { Download { 'Descarga' } Install { 'Instalación' } }
        foreach ($key in $script:batchKeys) { Set-PackageProgress $progress $key 0 'En cola' }
        Render-PackageProgress
    }
    $engine = [powershell]::Create()
    $engine.Runspace = $worker
    [void]$engine.AddScript({
        param($motorPath,$maintenancePath,$operationName,$data,$downloadRoot,$sourceFolder,$progressState)
        $ErrorActionPreference = 'Stop'
        . $motorPath
        . $maintenancePath
        switch ($operationName) {
            Review { Get-DriverInventory $progressState }
            Download { Save-DriverPackages $data $downloadRoot $sourceFolder $progressState }
            Install { Invoke-DriverInstallation $data $progressState }
            Rollback { Restore-DeviceDriver $data $progressState }
            Maintain { Get-MaintenancePlan $progressState }
            Clean { Invoke-MaintenancePlan $data $downloadRoot $progressState }
            Smoke { 'worker-ready' }
        }
    }.ToString()).AddArgument($motor).AddArgument($maintenanceCode).AddArgument($operation).
        AddArgument($payload).AddArgument($root).AddArgument($localFolder).AddArgument($progress)
    $script:work = @{ Engine=$engine; Handle=$engine.BeginInvoke(); Operation=$operation; ReturnPhase=$script:phase }
    $script:phase = $phase
    Sync-UI
}

function Start-Review {
    $script:onHome = $false
    $script:locked.Clear()
    $script:restartPending.Clear()
    $script:lookupRows.Clear()
    Start-Task Review $null Review
}

function Start-Download([switch]$AcceptTerms, $Packages) {
    if ($script:phase -ne 'Results') { return }
    $selection = if ($Packages) { $Packages } else { @(Get-PickedPackages) }
    $pending = @($selection | Where-Object { -not $script:prepared.ContainsKey($_.Key) })
    if (-not $pending.Count) { return }
    if (-not $isAdministrator -and $pending.Kind -contains 'WU') {
        $status.Text = 'Para descargar desde Windows Update, vuelve a abrir PointPC.exe y acepta el permiso inicial de Windows.'
        return
    }
    $terms = @(Get-PendingTerms $pending)
    if ($terms.Count -and -not $AcceptTerms) {
        $status.Text = 'Los controladores están listos para descargar. Revisa el resumen de los términos y continúa.'
        return
    }
    foreach ($package in $terms) { $script:acceptedTerms[(Get-DriverTermsKey $package)] = $true }
    Start-Task Download $pending Download
}

function Set-PackageResult($result, $state, $deselect, $lock) {
    foreach ($row in $grid.Rows) {
        if ($row.Tag.Package.Key -ne $result.Package.Key) { continue }
        $row.Cells[2].Value = $state
        $row.Tag.State = $state
        $row.Cells[2].ToolTipText = if ($result.Error) { $result.Error } else { Get-DeviceAdvice $row.Tag.Device }
        $row.Tag | Add-Member NoteProperty Recovery $(if ($result.Error) { 'Download' }) -Force
        if ($deselect) { $row.Cells[0].Value = $false }
        if ($lock) { $row.Cells[0].ReadOnly = $true }
    }
}

function Show-InstallationResults($report) {
    $before = @{}
    foreach ($row in $grid.Rows) { $before[$row.Tag.Device.Instance] = $row.Tag.Device }
    $current = @{}
    foreach ($device in @($report.Inventory.Devices)) {
        if ($device) { $current[$device.Instance] = $device }
    }
    $outcomes = @{}
    foreach ($item in $report.Items) {
        $outcomes[$item.Package.Key] = $item
        if ($item.NeedsDownload) { $script:prepared.Remove($item.Package.Key) }
    }
    $verified = 0
    $unresolved = 0
    $script:phase = 'Results'
    $script:painting = $true
    try {
        foreach ($row in $grid.Rows) {
            $entry = $row.Tag
            if (-not $entry.Package -or -not $outcomes.ContainsKey($entry.Package.Key)) { continue }
            $item = $outcomes[$entry.Package.Key]
            $id = $entry.Device.Instance
            $device = $current[$id]
            $entry | Add-Member NoteProperty Verified $true -Force
            if ($device) { $entry.Device = $device }
            $entry.State = if ($device -and $device.Code -eq 0 -and ($item.Error -eq $null -or $before[$id].Code -ne 0)) {
                $verified++
                $script:locked[$id] = $true
                if ($before[$id].Code -eq 0 -and $before[$id].Version -eq $device.Version) { 'Versión sin cambios' }
                else { 'Verificado por Windows' }
            } elseif ($item.NeedsDownload) { $unresolved++; 'Necesita descargarse de nuevo' }
              elseif ($item.Error) { $unresolved++; 'Error de instalación' }
              elseif ($item.Reboot) { $unresolved++; 'Pendiente de reinicio' }
              elseif ($device) { $unresolved++; "Sigue con error · código $($device.Code)" }
              else { $unresolved++; 'Pendiente de verificar' }
            if ($item.Reboot -and -not $script:locked.ContainsKey($id)) { $script:restartPending[$id] = $true }
            $canRetry = -not $script:locked.ContainsKey($id) -and -not $script:restartPending.ContainsKey($id) -and (Test-DeviceSearchable $entry.Device)
            $entry | Add-Member NoteProperty Recovery $(if ($canRetry) { if ($item.NeedsDownload) { 'Download' } else { 'Install' } }) -Force
            $row.Cells[0].Value = $canRetry
            $row.Cells[0].ReadOnly = $script:locked.ContainsKey($id) -or $script:restartPending.ContainsKey($id)
            $row.Cells[2].Value = $entry.State
            $row.Cells[2].ToolTipText = if ($item.Error) { $item.Error } else { Get-DeviceAdvice $entry.Device }
            if ($device) { $row.Cells[3].Value = if ($device.Version) { $device.Version } else { '—' } }
        }
    } finally { $script:painting = $false }
    if ($report.Inventory) {
        $script:inventory.Devices = @($script:inventory.Devices | ForEach-Object {
            if ($current.ContainsKey($_.Instance)) { $current[$_.Instance] } else { $_ }
        })
    }
    $status.Text = "$verified dispositivos sin error después de la comprobación · $unresolved por resolver."
    if ($report.Items.Reboot -contains $true) { $status.Text += ' Reinicia Windows para completar los cambios.' }
    elseif ($unresolved) { $status.Text += ' Puedes reintentar o consultar las opciones de recuperación en Herramientas.' }
}

function Render-PackageProgress {
    $snapshot = Get-OverallPackageProgress $script:batchKeys $progress
    if (-not $snapshot) { return }
    $caption = "$script:batchName  ·  $($snapshot.Percent)% general  ·  $($snapshot.Finished) de $($snapshot.Total) procesados"
    if ($overall.Text -ne $caption) { $overall.Text = $caption }
    Render-BrandProgress $mainBar $snapshot.Percent
    foreach ($row in $grid.Rows) {
        $key = $row.Tag.Package.Key
        if (-not $key) { continue }
        $item = $null
        if (-not $progress.Packages.TryGetValue($key,[ref]$item)) { continue }
        $cell = $row.Cells['Avance']
        if ($null -eq $cell.Value -or $cell.Value -ne $item.Percent) { $cell.Value = $item.Percent }
        if ($row.Cells['Estado'].Value -ne $item.State) { $row.Cells['Estado'].Value = $item.State }
    }
}

function Complete-Task {
    $job = $script:work
    $script:work = $null
    try {
        $result = @($job.Engine.EndInvoke($job.Handle))
        if ($script:exitRequested) { return }
        if ($job.Operation -in @('Download','Install')) { Render-PackageProgress }
        switch ($job.Operation) {
            Review {
                $script:inventory = $result[0]
                $description.Text = $script:inventory.Machine
                Show-Inventory
                if ($script:optimization) {
                    Set-Selection Optimize
                    if (@(Get-PickedRows).Count) { Start-Lookup }
                    else { Start-OptimizationPlan }
                } elseif ($CheckReview) {
                    if (-not $form.Visible -or -not $script:inventory.Machine) {
                        throw 'La revisión no mantuvo activa la ventana o no obtuvo el inventario.'
                    }
                    $script:reviewChecks++
                    if ($script:reviewChecks -eq 1) { $retry.PerformClick() }
                    else { $form.Close() }
                } elseif ($automatic.Checked -and @(Get-PickedRows).Count) { Start-Lookup }
            }
            Download {
                $script:phase = 'Results'
                foreach ($r in $result) {
                    if ($r.Error) { Set-PackageResult $r 'Error de descarga' $false $false }
                    else {
                        $script:prepared[$r.Package.Key] = $r
                        Set-PackageResult $r 'Listo para instalar' $false $false
                    }
                }
                $failed = @($result | Where-Object Error).Count
                $ready = @(Get-PickedPackages | Where-Object { $script:prepared.ContainsKey($_.Key) }).Count
                $status.Text = if ($ready) { "$ready paquetes listos. Autoriza la instalación cuando quieras aplicar los cambios." }
                               else { 'No quedó ningún paquete listo para instalar.' }
                if ($failed) { $status.Text += " $failed errores. Pasa el cursor sobre el estado para ver el detalle." }
                if ($script:optimization) { Start-OptimizedInstallation }
            }
            Install {
                Show-InstallationResults $result[0]
                if ($script:optimization) {
                    $script:optimization.Summary = ($script:optimization.Summary,$status.Text | Where-Object { $_ }) -join ' '
                    Start-OptimizedCleanup -RestartPending:($result[0].Items.Reboot -contains $true)
                }
            }
            Rollback {
                if ($result[0].NoBackup) { $status.Text = 'Windows no conserva un controlador anterior para este dispositivo.' }
                else {
                    if ($result[0].Inventory) { $script:inventory = $result[0].Inventory }
                    $script:locked.Remove($result[0].Instance)
                    $script:restartPending.Remove($result[0].Instance)
                    $script:lookupRows.Remove($result[0].Instance)
                    Show-Inventory -PreserveSelection
                    $status.Text = if ($result[0].Reboot) { 'Windows restauró el controlador anterior. Reinicia para completar el cambio.' }
                                   elseif ($result[0].Inventory) { 'Windows restauró el controlador anterior. Revisa el estado actualizado.' }
                                   else { 'Windows restauró el controlador anterior. Pulsa «Volver a revisar» para confirmar el estado.' }
                }
            }
            Maintain {
                if ($script:optimization) { Confirm-Optimization $result[0] }
                elseif ($script:residueWindow) { Set-ResidueReport $script:residueWindow $result[0] }
                else { $status.Text = 'Análisis de residuos terminado. Pulsa «Buscar residuos» para volver a ver la lista.' }
            }
            Clean {
                $changes = @($result[0].Items | Where-Object { $_.Outcome -notlike 'Omitido:*' }).Count
                $allChanges = @($result[0].Items).Count
                $script:lastMaintenanceLog = $result[0].Log
                $status.Text = "$changes de $allChanges cambios aplicados. El informe está en Herramientas y los respaldos en Descargas."
                if ($result[0].Items.Outcome -contains 'Reinicio pendiente') { $status.Text += ' Windows solicita reiniciar.' }
                if ($script:optimization) {
                    Complete-Optimization $script:optimization.Summary $status.Text
                } elseif ($script:residueWindow) {
                    $window = $script:residueWindow
                    $window.LastSummary = "$changes de $allChanges cambios aplicados. Consulta los detalles en «Ver informe»."
                    if ($result[0].Items.Outcome -contains 'Reinicio pendiente') { $window.LastSummary += ' Windows solicita reiniciar.' }
                    $window.Busy = $false
                    Start-ResidueTask $window Maintain
                }
            }
            Smoke {
                if ($result[0] -ne 'worker-ready') { throw 'El proceso en segundo plano no respondió.' }
                $script:testPassed = $true
                $form.Close()
            }
        }
    } catch {
        $script:optimization = $null
        $script:phase = $job.ReturnPhase
        $status.Text = "No se pudo completar la operación. $($_.Exception.Message)"
        if ($script:residueWindow -and $job.Operation -in @('Maintain','Clean')) {
            $script:residueWindow.Busy = $false
            $script:residueWindow.Status.Text = "$($status.Text) Pulsa «Reanalizar» para actualizar la lista."
            Sync-ResidueWindow $script:residueWindow
        }
        if ($SmokeTest -or $CheckReview) {
            [Console]::Error.WriteLine($status.Text)
            $form.Close()
        }
    } finally {
        $job.Engine.Dispose()
        if ($script:exitRequested) { $form.Close() }
        else { Sync-UI }
    }
}

$timer = New-Object Windows.Forms.Timer
$timer.Interval = 70
$timer.Add_Tick({
    if ($script:work -and $script:work.Operation -in @('Download','Install')) {
        Render-PackageProgress
    } elseif (($script:work -or $script:lookup) -and -not $script:batchKeys.Count) {
        $script:motion = ($script:motion + 7) % 200
        Render-BrandProgress $mainBar $script:motion -Moving
        if ($script:residueWindow) { Render-BrandProgress $script:residueWindow.Progress $script:motion -Moving }
    }
    if ($script:lookup) { Finish-Lookup }
    if ($script:work) {
        if ($script:work.Handle.IsCompleted) { Complete-Task }
        else {
            $status.Text = if ($script:exitRequested) { "Cerrando PointPC al terminar la operación activa. $($progress.Text)" } else { $progress.Text }
            if ($script:residueWindow -and $script:residueWindow.Status.Text -ne $progress.Text) {
                $script:residueWindow.Status.Text = $progress.Text
            }
        }
    }
})

$grid.Add_CellValueChanged({ Sync-UI })
$grid.Add_SelectionChanged({ Sync-UI })
$all.Add_Click({ if ($all.CheckState -eq 'Checked') { Set-Selection None } else { Set-Selection All } })
$missing.Add_Click({ Set-Selection Missing })
$scope.Add_CheckedChanged({
    if ($script:phase -eq 'Select') { Show-Inventory -PreserveSelection }
    elseif ($script:phase -eq 'Results') { Update-DriverRows -PreserveSelection; Sync-UI }
})
$retry.Add_Click({ Start-Review })
$script:cancelLookupButton.Add_Click({ Finish-Lookup -CancelSearch })
$reviewCard.Add_Click({ Start-Review })
$optimizeCard.Add_Click({ Start-Optimization })
$residueCard.Add_Click({ Show-ResidueWindow })
$manualCard.Add_Click({ Show-PointPCHelp $form })
$backHome.Add_Click({
    $script:onHome = $true
    $description.Text = 'Encuentra e instala los controladores que le faltan a tu PC'
    $status.Text = $initialStatus
    Sync-UI
})
$exitButton.Add_Click({ $form.Close() })
$maintenanceLogSource.Add_Click({ Open-MaintenanceReport })
$helpButton.Add_Click({ Show-PointPCHelp $form })
$form.Add_KeyDown({
    param($sender,$eventArgs)
    if ($eventArgs.KeyCode -eq 'F1') {
        $eventArgs.SuppressKeyPress = $true
        Show-PointPCHelp $sender
    }
})
$trustSource.Add_Click({
    $signature = if ($LauncherPath) { Get-AuthenticodeSignature -LiteralPath $LauncherPath }
    $origin = if ($signature.Status -eq 'Valid') {
        $publisher = $signature.SignerCertificate.GetNameInfo([Security.Cryptography.X509Certificates.X509NameType]::SimpleName,$false)
        "Windows verificó la firma de: $publisher. Compara ese nombre con el del sitio oficial."
    } elseif ($LauncherPath -and $signature.Status -ne 'NotSigned') {
        'Windows no pudo validar la firma de esta copia. Descarga otra desde el sitio oficial.'
    } else { 'Esta copia aún no tiene firma digital. Obtén PointPC desde el sitio oficial y compara el SHA-256 publicado allí.' }
    $answer = [Windows.Forms.MessageBox]::Show($form, "$origin`n`n¿Abrir el sitio oficial de PointPC?", 'Origen de PointPC','YesNo','Information')
    if ($answer -eq 'Yes') { Start-Process $brandUrl }
})
$termsSource.Add_Click({ Show-DriverTerms @(Get-PendingTerms @(Get-PickedPackages)) })
$managerSource.Add_Click({ Start-Process -FilePath (Join-Path $env:SystemRoot 'System32\mmc.exe') -ArgumentList 'devmgmt.msc' })
$rollbackSource.Add_Click({
    $device = $grid.CurrentRow.Tag.Device
    if (-not (Test-DriverRollbackDevice $device)) { return }
    if ([Windows.Forms.MessageBox]::Show($form, "¿Quieres que Windows recupere la versión anterior de $($device.Name)?", 'Volver al controlador anterior','YesNo','Question') -eq 'Yes') {
        Start-Task Rollback $device $script:phase
    }
})
$details.Add_Click({ $sources.Show($details,[Drawing.Point]::new(0,0),[Windows.Forms.ToolStripDropDownDirection]::AboveRight) })
$vendorSource.Add_Click({ if ($script:inventory.Vendor) { Start-Process $script:inventory.Vendor } })
$copyIds.Add_Click({
    $ids = @($grid.CurrentRow.Tag.Device.HardwareIds)
    if ($ids.Count) {
        [Windows.Forms.Clipboard]::SetText(($ids -join [Environment]::NewLine))
        $status.Text = 'Se copiaron los IDs de hardware del dispositivo seleccionado.'
    }
})
$deviceSource.Add_Click({
    $entry = $grid.CurrentRow.Tag
    if ($entry.Package.Page) { Start-Process $entry.Package.Page }
    elseif ($entry.ManualPage) { Start-Process $entry.ManualPage }
    elseif ($entry.Device.Ids.Count) {
        $qualified = @(Get-QualifiedCatalogIds $entry.Device)
        $id = [Uri]::EscapeDataString($(if ($qualified.Count) { $qualified[0] } else { $entry.Device.Ids[0] }))
        Start-Process "https://www.catalog.update.microsoft.com/Search.aspx?q=$id"
    }
})
$open.Add_Click({
    try {
        [void](New-Item -ItemType Directory -Path $root -Force)
        Start-Process -FilePath "$env:SystemRoot\explorer.exe" -ArgumentList ('"' + $root + '"')
    } catch { $status.Text = $_.Exception.Message }
})
$primary.Add_Click({
    if ($script:work -or $script:lookup) { return }
    [void]$grid.EndEdit()
    if ($script:phase -eq 'Idle') { Start-Review; return }
    $packages = @(Get-PickedPackages)
    $pending = @($packages | Where-Object { -not $script:prepared.ContainsKey($_.Key) })
    switch (Get-WorkflowAction $script:phase @(Get-PickedRows).Count $pending.Count ($packages.Count - $pending.Count)) {
        Search { Start-Lookup }
        Download { Start-Download -AcceptTerms }
        Install { Start-Task Install @($packages | ForEach-Object { $script:prepared[$_.Key] }) Install }
    }
})
$form.Add_FormClosing({
    param($sender,$eventArgs)
    $script:exitRequested = $true
    $script:optimization = $null
    if ($script:lookup) { Finish-Lookup -CancelSearch }
    if ($script:work) {
        $eventArgs.Cancel = $true
        $progress.CancelRequested = $true
        $request = $progress.ActiveRequest
        if ($request) { try { $request.Abort() } catch { } }
        $status.Text = 'Cerrando PointPC al terminar la operación activa.'
        Sync-UI
    }
})

Sync-UI
$form.Add_Shown({
    Sync-UI
    if ($CheckStartup) {
        $helpCheck = $null
        try {
            $helpCheck = New-PointPCHelp 'portable'
            $script:startupShown = $form.Visible -and $homeMenu.Visible -and $optimizeCard.Visible -and $exitButton.Visible -and
                $helpCheck.Controls['Contenido'].Text -like '*PointPC.exe*'
        } catch { $script:startupError = $_.Exception.Message }
        finally {
            if ($helpCheck) { $helpCheck.Dispose() }
            $form.Close()
        }
        return
    }
    if ($CheckReview) {
        $automatic.Checked = $false
        $reviewCard.PerformClick()
    }
})
if ($SmokeTest) {
    $form.Add_Shown({
        try {
            if (-not $homeMenu.Visible -or $grid.Visible -or -not $exitButton.Visible -or $optimizeCard.Tag.Icon.Width -lt 40 -or
                @($homeMenu.Controls | Where-Object { -not $_.Tag.Description -or -not $_.AccessibleDescription }).Count) {
                throw 'El inicio debe ofrecer acciones con iconos grandes y un botón Salir.'
            }
            if ($PreviewPath) {
                $preview = New-Object Drawing.Bitmap($form.Width,$form.Height)
                try {
                    $form.DrawToBitmap($preview,[Drawing.Rectangle]::new(0,0,$form.Width,$form.Height))
                    $preview.Save($PreviewPath,[Drawing.Imaging.ImageFormat]::Png)
                } finally { $preview.Dispose() }
            }
            $helpCheck = New-PointPCHelp 'residuos'
            try {
                if ($helpCheck.Controls['Contenido'].Text -notlike '*Reanalizar*') { throw 'La guía de residuos no se abrió directamente.' }
                $helpCheck.Controls['Temas'].SelectedIndex = 0
                if ($helpCheck.Controls['Contenido'].Text -notlike '*Revisar controladores*') { throw 'El contenido de la guía no respondió al cambiar de tema.' }
            } finally { $helpCheck.Dispose() }

            $residueCheck = New-ResidueWindow
            $testResult = @{ Error=$null }
            $residueCheck.Form.Add_Shown({
                try {
                    $fixtures = @(
                        [pscustomobject]@{Kind='Device'; Name='Adaptador Wi-Fi anterior'; Detail='Red · desconectado'; Id='old-net'},
                        [pscustomobject]@{Kind='Protected'; Name='Procesador anterior'; Detail='Procesador · protegido'; Id='old-cpu'},
                        [pscustomobject]@{Kind='Alias'; Name='Ethernet 3'; Detail='→ Ethernet'; Id='alias'}
                    )
                    Set-ResidueReport $residueCheck ([pscustomobject]@{Items=$fixtures})
                    $residueCheck.SelectAll.PerformClick()
                    if (@(Get-ResidueRows $residueCheck -Selected).Count -ne 2 -or $residueCheck.Review.Rows[1].Cells[0].Value) {
                        throw 'Seleccionar todo debe conservar las filas protegidas sin marcar.'
                    }
                    $residueCheck.ClearSelection.PerformClick()
                    if (@(Get-ResidueRows $residueCheck -Selected).Count -or $residueCheck.Clean.Enabled) {
                        throw 'Quitar selección debe impedir cualquier limpieza.'
                    }
                    $residueCheck.SelectAll.PerformClick()
                    Set-ResidueReport $residueCheck ([pscustomobject]@{Items=@($fixtures[2])})
                    if ($residueCheck.Review.Rows.Count -ne 1 -or @(Get-ResidueRows $residueCheck -Selected).Count -or -not $residueCheck.Recheck.Enabled) {
                        throw 'El nuevo análisis debe mostrar solo los resultados vigentes con la selección vacía.'
                    }
                    foreach ($button in $residueCheck.Form.Controls | Where-Object { $_ -is [Windows.Forms.Button] }) {
                        if (-not $button.AccessibleDescription) { throw "Falta la descripción de $($button.Text)." }
                    }
                } catch { $testResult.Error = $_ }
                finally { $residueCheck.Form.Close() }
            }.GetNewClosure())
            try { [void]$residueCheck.Form.ShowDialog($form) }
            finally { $residueCheck.Form.Dispose() }
            if ($testResult.Error) { throw $testResult.Error }

            $script:optimization = [pscustomobject]@{
                Packages=@()
                DriverRows=@([pscustomobject]@{
                    Device=[pscustomobject]@{Name='Wi-Fi de prueba'; Version='1.0'}
                    Package=[pscustomobject]@{Version='2.0'}
                    Available='2.0'; Source='Windows Update'
                })
            }
            $planCheck = New-ResidueWindow -Optimization
            try {
                $record = $planCheck.DriverGrid.Rows[0]
                if (-not $planCheck.DriverGrid.ReadOnly -or $record.Cells['Dispositivo'].Value -ne 'Wi-Fi de prueba' -or
                    $record.Cells['Acción'].Value -ne 'Actualizar' -or $record.Cells['Instalada'].Value -ne '1.0' -or
                    $record.Cells['Propuesta'].Value -ne '2.0' -or $record.Cells['Fuente'].Value -ne 'Windows Update') {
                    throw 'La vista previa debe detallar el dispositivo, las versiones y la fuente.'
                }
            } finally {
                $planCheck.Form.Dispose()
                $script:optimization = $null
            }

            $automatic.Checked = $false
            $script:onHome = $false
            $script:inventory = [pscustomobject]@{ Devices=@(); Build=26100; Architecture='AMD64' }
            Show-Inventory
            if ($primary.Enabled -or $all.Enabled) { throw 'Se activó la búsqueda con el inventario vacío.' }
            $device = [pscustomobject]@{
                Name='Intel UHD Graphics'; Ids=@('PCI\VEN_8086&DEV_9A68'); Class='Display'
                Instance='PCI\VEN_8086&DEV_9A68\EJEMPLO'; Code=28; NeedsDriver=$true; Version=$null
            }
            $script:inventory.Devices = @($device)
            Show-Inventory
            if (-not $primary.Enabled) { throw 'No se habilitó la búsqueda para el faltante seleccionado.' }
            Set-Selection None
            if ($primary.Enabled) { throw 'Se activó la búsqueda con selección vacía.' }
            Set-Selection All
            # Exercise the real completion and cancellation paths, including the UI updates.
            $doneProcess = [pscustomobject]@{HasExited=$true; ExitCode=0}
            $doneProcess | Add-Member ScriptMethod Dispose { }
            $lookupFile = Join-Path ([IO.Path]::GetTempPath()) ('PointPC-test-' + [guid]::NewGuid().ToString('N') + '.json')
            Set-Content -LiteralPath $lookupFile -Value '{"Offers":[]}' -Encoding UTF8
            $script:lookup = [pscustomobject]@{Process=$doneProcess; Path=$lookupFile}
            $script:phase = 'Search'
            Sync-UI
            Finish-Lookup -CancelSearch
            if ($script:phase -ne 'Select' -or $script:cancelLookupButton.Visible -or @(Get-PickedRows).Count -ne 1) {
                throw 'Cancelar no restauró la selección.'
            }
            $notMatched = [pscustomobject]@{
                Name='Controladora de bus SM'; Ids=@('PCI\VEN_0001&DEV_0001'); Code=28; NeedsDriver=$true
                Instance='PCI\VEN_0001&DEV_0001\EJEMPLO'
            }
            $fault = [pscustomobject]@{
                Name='Dispositivo PCI'; Ids=@('PCI\VEN_0001&DEV_0002'); Code=10; NeedsDriver=$false
                Instance='PCI\VEN_0001&DEV_0002\EJEMPLO'
            }
            $disabled = [pscustomobject]@{ Name='Periférico deshabilitado'; Code=22; Instance='USB\EJEMPLO' }
            $script:inventory.Devices = @($notMatched,$fault,$disabled)
            Show-Inventory
            if (@(Get-PickedRows).Count -ne 2 -or $grid.Rows.Count -ne 3) { throw 'La revisión omitió dispositivos con errores.' }
            Set-Selection Missing
            $lookupFile = Join-Path ([IO.Path]::GetTempPath()) ('PointPC-test-' + [guid]::NewGuid().ToString('N') + '.json')
            Set-Content -LiteralPath $lookupFile -Value '{"Offers":[]}' -Encoding UTF8
            $script:lookup = [pscustomobject]@{Process=$doneProcess; Path=$lookupFile}
            $script:searchTargets = @($notMatched)
            $script:phase = 'Search'
            Finish-Lookup
            if ($script:phase -ne 'Results' -or -not $primary.Enabled -or $primary.Text -ne 'Buscar selección' -or
                $grid.Rows.Count -ne 3 -or @(Get-PickedRows).Count -ne 1 -or $script:cancelLookupButton.Visible) {
                throw 'Una búsqueda sin coincidencias no dejó la interfaz lista para continuar.'
            }
            Set-Selection All
            if (@(Get-PickedRows).Count -ne 2) { throw 'Los dispositivos con errores deben seguir seleccionables.' }
            $script:inventory.Devices = @($device)
            Show-Inventory
            $lookupFile = Join-Path ([IO.Path]::GetTempPath()) ('PointPC-test-' + [guid]::NewGuid().ToString('N') + '.json')
            Set-Content -LiteralPath $lookupFile -Value '{"Offers":[]}' -Encoding UTF8
            $script:lookup = [pscustomobject]@{Process=$doneProcess; Path=$lookupFile}
            $script:searchTargets = @($device)
            $script:phase = 'Search'
            Sync-UI
            Finish-Lookup
            if ($script:phase -ne 'Results' -or $script:cancelLookupButton.Visible) { throw 'La búsqueda no salió del estado activo.' }
            if ($primary.Text -ne 'Aceptar y descargar' -or -not $primary.Enabled -or $guidance.Text -notlike '*Intel*') {
                throw 'El aviso de términos debe aparecer junto al botón de descarga.'
            }
            Start-Download
            if ($script:work -or $script:acceptedTerms.Count) { throw 'La preparación automática no debe aceptar términos desconocidos.' }
            $package = (Get-PickedPackages)[0]
            $script:prepared[$package.Key] = $true
            Set-PackageResult ([pscustomobject]@{ Package=$package }) 'Listo para instalar' $false $false
            Sync-UI
            if ($primary.Text -ne 'Autorizar instalación' -or -not $primary.Enabled) { throw 'No avanzó a la autorización de instalación.' }
            $wifi = @(Get-IntelPackages)[1]
            $network = [pscustomobject]@{ Name='Intel Wi-Fi 6E AX210'; Version='22.250.1.2'; Ids=@('PCI\VEN_8086&DEV_2725&SUBSYS_00208086'); Instance='PCI\VEN_8086&DEV_2725\EJEMPLO'; Code=10 }
            Add-DriverRow ([pscustomobject]@{ Device=$network; Package=$wifi; State='En cola'; Source='Intel'; Available=$wifi.Version }) $true $true
            $script:batchKeys = @($package.Key,$wifi.Key)
            $script:batchName = 'Descarga'
            $script:phase = 'Download'
            Set-PackageProgress $progress $package.Key 100 'Listo para instalar' -Settled
            Set-PackageProgress $progress $wifi.Key 56 'Descargando desde Intel'
            $status.Text = 'Descargando los paquetes seleccionados. La instalación espera tu autorización.'
            Render-PackageProgress
            Sync-UI
            if ($grid.Rows[1].Cells['Avance'].Value -ne 56 -or $overall.Text -notlike '*78% general*') {
                throw 'La tabla y la barra general no reflejan el progreso.'
            }
            $recovered = $device.PSObject.Copy()
            $recovered.Code = 0
            $recovered.NeedsDriver = $false
            $recovered.Version = '1.0.0.0'
            Show-InstallationResults ([pscustomobject]@{
                Items=@([pscustomobject]@{Package=$package},[pscustomobject]@{Package=$wifi})
                Inventory=[pscustomobject]@{Devices=@($recovered,$network)}
            })
            if ($grid.Rows[0].Cells[2].Value -ne 'Verificado por Windows' -or -not $grid.Rows[0].Cells[0].ReadOnly -or
                $grid.Rows[1].Cells[2].Value -notlike '*código 10' -or $grid.Rows[1].Cells[0].ReadOnly -or
                -not $grid.Rows[1].Cells[0].Value) {
                throw 'La confirmación debe distinguir un controlador activo de un error que continúa.'
            }
            Start-Task Smoke $null Results
        } catch {
            [Console]::Error.WriteLine($_.ToString())
            $form.Close()
        }
    })
}
$timer.Start()
[void]$form.ShowDialog()
$timer.Dispose()
$brandLogo.Image.Dispose()
$sources.Dispose()
$form.Dispose()
$script:controlHints.Dispose()
$worker.Dispose()
foreach ($icon in $icons.Values) { $icon.Dispose() }
if ($SmokeTest -and -not $script:testPassed) { exit 1 }
if ($CheckStartup) {
    if (-not $script:startupShown) { throw ("No se pudo comprobar la ventana principal o la guía integrada. $script:startupError".Trim()) }
    Write-Output 'PointPC mostró la ventana principal y cargó la guía integrada.'
}
if ($CheckReview) {
    if ($script:reviewChecks -ne 2) { throw 'No se completaron las dos revisiones de diagnóstico.' }
    Write-Output 'PointPC completó dos revisiones del equipo en la misma ventana.'
}
