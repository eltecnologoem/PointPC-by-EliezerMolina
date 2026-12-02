function Get-DriverTermsKey($package) {
    if ($package.Kind -in @('EXE','ZIP','ASUSZIP')) { return "$($package.Key)/$($package.Hash)" }
    if ($package.Terms) {
        $sha = [Security.Cryptography.SHA256]::Create()
        try { return "$($package.Key)/$([BitConverter]::ToString($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($package.Terms))))" }
        finally { $sha.Dispose() }
    }
}

function Show-DriverTerms($packages, $owner = $form) {
    $notes = @(foreach ($pkg in $packages) {
        if ($pkg.Terms) { "$($pkg.Title)$([Environment]::NewLine)$($pkg.Terms)" }
    })
    $vendors = @($packages | Where-Object Kind -in @('EXE','ZIP','ASUSZIP'))
    if (-not $vendors.Count -and -not $notes.Count) { return }
    $dialog = New-Object Windows.Forms.Form
    $dialog.Text = 'Términos de los controladores'
    $dialog.StartPosition = 'CenterParent'
    $dialog.ClientSize = New-Object Drawing.Size(690,460)
    $dialog.Font = $form.Font
    $dialog.BackColor = $background
    $dialog.ForeColor = $white
    $termsBox = New-Object Windows.Forms.TextBox
    $termsBox.SetBounds(15,15,660,345)
    $termsBox.Multiline = $true
    $termsBox.ReadOnly = $true
    $termsBox.ScrollBars = 'Vertical'
    $termsBox.BackColor = $surface
    $termsBox.ForeColor = $white
    if ($vendors.Count) { $notes = @('Consulta los términos del fabricante en los enlaces de abajo.') + $notes }
    $termsBox.Text = $notes -join ([Environment]::NewLine * 2 -join '')
    $dialog.Controls.Add($termsBox)
    $x = 15
    foreach ($pkg in $vendors) {
        $link = New-Object Windows.Forms.LinkLabel
        $link.Text = switch ($pkg.Kind) {
            ZIP { 'Términos de Wi-Fi Intel' }
            EXE { 'Términos de gráficos Intel' }
            ASUSZIP { 'Términos de ASUS' }
        }
        $link.Tag = $pkg.Page
        $link.LinkColor = $highlight
        $link.ActiveLinkColor = $white
        $link.SetBounds($x,373,220,28)
        Set-ControlHint $link 'Abre los términos del fabricante en el navegador.'
        $link.Add_LinkClicked({ param($sender,$eventArgs) Start-Process $sender.Tag })
        $dialog.Controls.Add($link)
        $x += 225
    }
    $cancel = New-Button $dialog 'Cerrar' close 562 409 113 'Cierra los términos y vuelve a PointPC.'
    $cancel.DialogResult = 'Cancel'
    $dialog.CancelButton = $cancel
    try { [void]$dialog.ShowDialog($owner) } finally { $dialog.Dispose() }
}
