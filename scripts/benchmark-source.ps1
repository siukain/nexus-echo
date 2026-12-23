param([Parameter(Mandatory)][ValidatePattern('^MC-Synthetic-[0-9a-f]{32}$')][string]$Title,[int]$StaticSeconds=0)
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$form = New-Object Windows.Forms.Form
$form.Text=$Title
$form.FormBorderStyle='FixedSingle'
$form.MaximizeBox=$false
$form.MinimizeBox=$false
$form.AutoScaleMode='None'
$form.ClientSize=New-Object Drawing.Size(640,360)
$form.StartPosition='Manual'
$form.Location=New-Object Drawing.Point(10,20)
$form.BackColor=[Drawing.Color]::FromArgb(25,37,47)
$form.ForeColor=[Drawing.Color]::White
$label=New-Object Windows.Forms.Label
$label.Dock='Fill'
$label.TextAlign='MiddleCenter'
$label.Font=New-Object Drawing.Font('Segoe UI',22)
$label.Text="Nexus Echo`nPrueba local · estática"
$form.Controls.Add($label)
$clock=[Diagnostics.Stopwatch]::StartNew()
$timer=New-Object Windows.Forms.Timer
$timer.Interval=if($env:MC_SYNC_MARKERS -eq "1"){10}else{66}
$timer.add_Tick({
  if ($env:MC_SYNC_MARKERS -eq "1") {
    $ms=[Math]::Floor([Diagnostics.Stopwatch]::GetTimestamp()*1000.0/[Diagnostics.Stopwatch]::Frequency)
    $label.Text=""
    $color=if (($ms%2000) -lt 400) {[Drawing.Color]::White}else{[Drawing.Color]::Black}
    if($label.BackColor -ne $color){$label.BackColor=$color;$label.Refresh()}
  } elseif ($clock.Elapsed.TotalSeconds -ge $StaticSeconds) {
    $label.Text="Nexus Echo`nPrueba local · "+$clock.Elapsed.ToString('mm\:ss\.ff')
  }
})
if ($env:NEXUS_MEETING_TEST) {
  $form.add_Shown({ [Console]::WriteLine("READY") })
}
$timer.Start()
try { [void]$form.ShowDialog() } finally { $timer.Dispose(); $form.Dispose() }

