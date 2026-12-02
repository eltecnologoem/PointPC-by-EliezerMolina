function Get-ResidueRows($window, [switch]$Selected) {
    $window.Review.Rows | Where-Object { -not $_.Cells[0].ReadOnly -and (-not $Selected -or $_.Cells[0].Value -eq $true) }
}

function Sync-ResidueWindow($window) {
    if ($window.Updating) { return }
    $available = @(Get-ResidueRows $window).Count
    $marked = @(Get-ResidueRows $window -Selected).Count
    $active = $window.Ready -and -not $window.Busy
    $window.Review.Enabled = $active
    $window.SelectAll.Enabled = $active -and $available -gt $marked
    $window.ClearSelection.Enabled = $active -and $marked -gt 0
    $window.Clean.Enabled = $active -and ($marked -gt 0 -or $window.DriverOption.Checked) -and $isAdministrator
    $window.Recheck.Enabled = -not $window.Busy
    $window.ViewReport.Enabled = -not $window.Busy -and [bool]$script:lastMaintenanceLog
    $window.Dismiss.Enabled = $script:work.Operation -ne 'Clean'
    $window.Progress.Rail.Visible = $window.Busy
    $window.Count.Text = if ($window.Ready) { "Cambios de limpieza seleccionados: $marked de $available" } else { '' }
    if ($window.DriverGrid) {
        $window.DriverGrid.DefaultCellStyle.ForeColor = if ($window.DriverOption.Checked) { $white } else { $muted }
    }
}

function Set-ResidueSelection($window, [bool]$select) {
    if ($window.Busy -or -not $window.Ready) { return }
    $window.Updating = $true
    try {
        foreach ($row in Get-ResidueRows $window) { $row.Cells[0].Value = $select }
    } finally { $window.Updating = $false }
    Sync-ResidueWindow $window
}

function Set-ResidueReport($window, $report) {
    $window.Updating = $true
    try {
        $window.Review.Rows.Clear()
        $labels = @{Device='Dispositivo';Protected='Protegido';Driver='Controlador';Alias='Nombre de red'}
        foreach ($item in $report.Items) {
            $change = switch ($item.Kind) {
                Device { "Quitar referencia de Windows · $($item.Detail)" }
                Driver { "Respaldar y retirar · $($item.Detail)" }
                Alias { "Renombrar $($item.Detail)" }
                Protected { $item.Detail }
            }
            $index = $window.Review.Rows.Add($false,$labels[$item.Kind],$item.Name,$change)
            $row = $window.Review.Rows[$index]
            $row.Tag = $item
            $row.Cells[2].ToolTipText = $item.Id
            $row.Cells[3].ToolTipText = $change
            if ($item.Kind -eq 'Protected') {
                $row.Cells[0].ReadOnly = $true
                $row.Cells[0].ToolTipText = 'Windows conserva este componente protegido.'
                $row.DefaultCellStyle.ForeColor = $muted
            }
        }
    } finally { $window.Updating = $false }
    $window.Ready = $true
    $window.Busy = $false
    $result = if ($window.Review.Rows.Count -eq 0) { 'No se encontraron residuos de hardware.' }
              elseif (-not @(Get-ResidueRows $window).Count) { 'Todos los elementos detectados están protegidos.' }
              elseif ($window.DriverOption) { 'Confirma los cambios seleccionados.' }
              else { 'Revisa la selección antes de limpiar.' }
    $privileges = if (-not $isAdministrator -and ($window.DriverOption -or @(Get-ResidueRows $window).Count)) {
        if ($report.Warning -like '*administrador*') { 'Vista de solo lectura.' }
        else { 'Vista de solo lectura. Abre PointPC como administrador para aplicar cambios.' }
    }
    $window.Status.Text = ($window.LastSummary,$result,$report.Warning,$privileges | Where-Object { $_ }) -join ' '
    Sync-ResidueWindow $window
}

function Start-ResidueTask($window, $operation, $items) {
    if ($window.Busy -or $script:work -or $script:lookup) { return }
    try {
        Start-Task $operation $items $script:phase
        if (-not $script:work) { return }
        $window.Busy = $true
        $window.Ready = $false
        $window.Status.Text = $progress.Text
    } catch { $window.Status.Text = "No se pudo iniciar la operación. $($_.Exception.Message)" }
    Sync-ResidueWindow $window
}

function Open-MaintenanceReport {
    if ($script:lastMaintenanceLog -and (Test-Path -LiteralPath $script:lastMaintenanceLog -PathType Leaf)) {
        Invoke-Item -LiteralPath $script:lastMaintenanceLog
    } else {
        $message = 'El informe ya no está en la carpeta de descargas.'
        if ($script:residueWindow) { $script:residueWindow.Status.Text = $message }
        else { $status.Text = $message }
    }
}

function New-ResidueWindow([switch]$Optimization) {
    $dialog = New-Object Windows.Forms.Form
    $dialog.Text = 'Residuos de hardware'
    $dialog.StartPosition = 'CenterParent'
    $dialog.ClientSize = New-Object Drawing.Size(890,550)
    $dialog.MinimumSize = New-Object Drawing.Size(744,475)
    $dialog.AutoScaleMode = 'Dpi'
    $dialog.KeyPreview = $true
    $dialog.BackColor = $background
    $dialog.ForeColor = $white
    $dialog.Font = $form.Font
    Enable-DisabledButtonHints $dialog

    $heading = New-Label $dialog 'Residuos de hardware' 21 13 650 33
    $heading.Font = New-Object Drawing.Font('Segoe UI',17,[Drawing.FontStyle]::Bold)
    $hint = New-Label $dialog 'Marca el hardware que ya retiraste. Un dispositivo ausente también puede estar apagado o desconectado.' 22 51 840 36
    $hint.ForeColor = $muted
    $hint.Anchor = 'Top,Left,Right'
    $markAll = New-Button $dialog 'Seleccionar todo' select 21 90 153 'Marca todas las filas que admiten limpieza. Revisa la selección antes de continuar.'
    $clear = New-Button $dialog 'Quitar selección' close 183 90 152 'Desmarca todas las filas.'
    $refresh = New-Button $dialog 'Reanalizar' refresh 722 90 147 'Actualiza la lista de residuos. La selección vuelve a quedar vacía.'
    $refresh.Anchor = 'Top,Right'
    $review = New-Grid $dialog 21 143 848 255 ([ordered]@{ Tipo=110; Elemento=235; Cambio=275 })
    $count = New-Label $dialog '' 22 405 680 22
    $count.Anchor = 'Bottom,Left,Right'
    $note = New-Label $dialog 'Preparando el análisis…' 22 431 847 57
    $note.Anchor = 'Bottom,Left,Right'
    $note.ForeColor = $muted
    $bar = New-BrandProgress $dialog 21 488 848 6

    $viewReport = New-Button $dialog 'Ver informe' folder 21 502 126 'Abre el informe de la última limpieza y la ubicación de los respaldos.'
    $help = New-Button $dialog 'Ayuda' help 156 502 95 'Explica cómo elegir y limpiar residuos de hardware.'
    $dismiss = New-Button $dialog 'Cerrar' close 542 502 115 'Cierra la lista de residuos y vuelve a la ventana principal.'
    $apply = New-Button $dialog 'Limpiar selección' clean 667 502 202 'Aplica los cambios marcados y comprueba de nuevo el equipo.' -Primary
    $viewReport.Anchor = $help.Anchor = 'Bottom,Left'
    $dismiss.Anchor = $apply.Anchor = 'Bottom,Right'
    $dismiss.DialogResult = 'Cancel'
    $dialog.CancelButton = $dismiss

    $driverOption = $null
    $driverGrid = $null
    if ($Optimization) {
        $dialog.ClientSize = New-Object Drawing.Size(1050,666)
        $dialog.MinimumSize = New-Object Drawing.Size(806,612)
        $dialog.Text = $heading.Text = 'Revisar optimización'
        $hint.Text = 'Revisa el plan antes de aplicarlo. Marca solo los dispositivos que ya retiraste.'
        $refresh.Visible = $false
        $viewReport.Visible = $false
        $markAll.SetBounds(21,331,153,40)
        $clear.SetBounds(183,331,152,40)
        $review.SetBounds(21,380,1008,163)
        $count.SetBounds(22,550,1006,22)
        $note.SetBounds(22,575,1006,46)
        $bar.Rail.SetBounds(21,621,1008,6)
        $help.SetBounds(21,618,95,40)
        $dismiss.SetBounds(701,618,115,40)
        $apply.SetBounds(827,618,202,40)
        [void](New-Label $dialog 'Residuos y nombres de red' 22 302 550 26)
        $driverRows = @($script:optimization.DriverRows)
        $driverOption = New-Object Windows.Forms.CheckBox
        $driverOption.SetBounds(22,83,300,36)
        $driverOption.Text = "Incluir controladores ($($driverRows.Count))"
        $driverOption.Checked = $driverOption.Enabled = $driverRows.Count -gt 0
        $dialog.Controls.Add($driverOption)
        Set-ControlHint $driverOption 'Incluye las actualizaciones y correcciones encontradas para los dispositivos compatibles.'
        $driverGrid = New-Grid $dialog 21 122 1008 168 ([ordered]@{ Dispositivo=332; Acción=98; Instalada=134; Propuesta=155; Fuente=142 })
        $driverGrid.Columns.Remove('Elegir')
        $driverGrid.ReadOnly = $true
        $driverGrid.Anchor = 'Top,Left,Right'
        $driverGrid.AccessibleName = 'Controladores propuestos'
        foreach ($entry in $driverRows) {
            $currentVersion = if ($entry.Device.Version) { $entry.Device.Version } else { '—' }
            $index = $driverGrid.Rows.Add($entry.Device.Name,(Get-OptimizationDriverAction $entry),$currentVersion,$entry.Available,$entry.Source)
            $driverGrid.Rows[$index].Cells[0].ToolTipText = ($entry.Device.Ids | Select-Object -First 1)
        }
        if (-not $driverRows.Count) { [void]$driverGrid.Rows.Add('Sin controladores propuestos.') }
        $driverGrid.ClearSelection()
        $terms = @(Get-PendingTerms $script:optimization.Packages)
        if ($terms.Count) {
            $termsButton = New-Button $dialog 'Ver términos' link 882 82 147 'Abre los términos aplicables a los paquetes seleccionados.'
            $termsButton.Anchor = 'Top,Right'
            $termsButton.Add_Click({ param($sender,$e) Show-DriverTerms @(Get-PendingTerms $script:optimization.Packages) ($sender.FindForm()) })
            $apply.Text = 'Aceptar y optimizar'
        } else { $apply.Text = 'Aplicar optimización' }
        Set-ControlHint $apply 'Autoriza la instalación y los cambios de residuos marcados. Incluye los términos si elegiste esos controladores.'
        $apply.DialogResult = 'OK'
    }
    $window = [pscustomobject]@{
        Form=$dialog; Review=$review; Status=$note; Count=$count; Progress=$bar
        SelectAll=$markAll; ClearSelection=$clear; Recheck=$refresh; Clean=$apply; ViewReport=$viewReport; Dismiss=$dismiss
        DriverOption=$driverOption; DriverGrid=$driverGrid
        Busy=$false; Ready=$false; Updating=$false; LastSummary=''
    }
    foreach ($control in $review,$markAll,$clear,$refresh,$apply) { $control.Tag = $window }
    $review.Add_CellValueChanged({ param($sender,$eventArgs) Sync-ResidueWindow $sender.Tag })
    $markAll.Add_Click({ param($sender,$eventArgs) Set-ResidueSelection $sender.Tag $true })
    $clear.Add_Click({ param($sender,$eventArgs) Set-ResidueSelection $sender.Tag $false })
    $refresh.Add_Click({
        param($sender,$eventArgs)
        $sender.Tag.LastSummary = ''
        Start-ResidueTask $sender.Tag Maintain
    })
    if ($driverOption) {
        $driverOption.Tag = $window
        $driverOption.Add_CheckedChanged({ param($sender,$e) Sync-ResidueWindow $sender.Tag })
    } else {
        $apply.Add_Click({
            param($sender,$eventArgs)
            $window = $sender.Tag
            [void]$window.Review.EndEdit()
            $selected = @(Get-ResidueRows $window -Selected | ForEach-Object { $_.Tag })
            if ($selected.Count) { Start-ResidueTask $window Clean $selected }
        })
    }
    $viewReport.Add_Click({ Open-MaintenanceReport })
    $help.Add_Click({ param($sender,$eventArgs) Show-PointPCHelp ($sender.FindForm()) 'residuos' })
    $dialog.Add_KeyDown({
        param($sender,$eventArgs)
        if ($eventArgs.KeyCode -eq 'F1') {
            $eventArgs.SuppressKeyPress = $true
            Show-PointPCHelp $sender 'residuos'
        }
    })
    $dialog.Add_FormClosing({
        param($sender,$eventArgs)
        if ($script:work.Operation -eq 'Clean') { $eventArgs.Cancel = $true }
    })
    Sync-ResidueWindow $window
    return $window
}

function Show-ResidueWindow {
    $script:residueWindow = New-ResidueWindow
    $dialog = $script:residueWindow.Form
    $dialog.Add_Shown({ Start-ResidueTask $script:residueWindow Maintain })
    try { [void]$dialog.ShowDialog($form) }
    finally {
        $script:residueWindow = $null
        $dialog.Dispose()
        if ($script:onHome -and -not $script:work) { $status.Text = $initialStatus }
    }
}
