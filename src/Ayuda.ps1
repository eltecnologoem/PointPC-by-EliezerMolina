$helpTopics = @(Get-Content -LiteralPath (Join-Path $PSScriptRoot 'assets\guia-pointpc.json') -Raw -Encoding UTF8 | ConvertFrom-Json)

function New-PointPCHelp($topicId = 'inicio') {
    $dialog = New-Object Windows.Forms.Form
    $dialog.Text = 'Guía de PointPC'
    $dialog.StartPosition = 'CenterParent'
    $dialog.ClientSize = New-Object Drawing.Size(810,500)
    $dialog.MinimumSize = New-Object Drawing.Size(700,440)
    $dialog.AutoScaleMode = 'Dpi'
    $dialog.Font = $form.Font
    $dialog.BackColor = $background
    $dialog.ForeColor = $white

    $heading = New-Label $dialog 'Guía de PointPC' 20 14 620 38
    $heading.Font = New-Object Drawing.Font('Segoe UI',20,[Drawing.FontStyle]::Bold)
    $topics = New-Object Windows.Forms.ListBox
    $topics.Name = 'Temas'
    $topics.AccessibleName = 'Temas de ayuda'
    $topics.SetBounds(20,65,195,363)
    $topics.Anchor = 'Top,Bottom,Left'
    $topics.IntegralHeight = $false
    $topics.BackColor = $surface
    $topics.ForeColor = $white
    $dialog.Controls.Add($topics)

    $body = New-Object Windows.Forms.TextBox
    $body.Name = 'Contenido'
    $body.AccessibleName = 'Contenido de la guía'
    $body.SetBounds(228,65,562,363)
    $body.Anchor = 'Top,Bottom,Left,Right'
    $body.Multiline = $true
    $body.ReadOnly = $true
    $body.ScrollBars = 'Vertical'
    $body.BackColor = $surface
    $body.ForeColor = $white
    $dialog.Controls.Add($body)

    $index = 0
    foreach ($topic in $helpTopics) {
        $number = $topics.Items.Add($topic.titulo)
        if ($topic.id -eq $topicId) { $index = $number }
    }
    $topics.Tag = [pscustomobject]@{ Items=$helpTopics; Body=$body }
    $topics.Add_SelectedIndexChanged({
        param($sender,$eventArgs)
        if ($sender.SelectedIndex -lt 0) { return }
        $topic = $sender.Tag.Items[$sender.SelectedIndex]
        $sender.Tag.Body.Text = (@($topic.titulo) + @($topic.parrafos)) -join "`r`n`r`n"
        $sender.Tag.Body.Select(0,0)
        $sender.Tag.Body.ScrollToCaret()
    })
    $topics.SelectedIndex = $index
    $closeHelp = New-Button $dialog 'Cerrar' close 676 446 114 'Cierra la guía y vuelve a PointPC.'
    $closeHelp.Anchor = 'Bottom,Right'
    $closeHelp.DialogResult = 'Cancel'
    $dialog.CancelButton = $closeHelp
    $dialog.ActiveControl = $topics
    return $dialog
}

function Show-PointPCHelp($owner, $topicId = 'inicio') {
    $dialog = New-PointPCHelp $topicId
    try { [void]$dialog.ShowDialog($owner) }
    finally { $dialog.Dispose() }
}
