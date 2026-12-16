param([Parameter(Mandatory=$true)][ValidateSet('resize','close','kill')][string]$Case)
$ErrorActionPreference = 'Stop'
$base = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$worker = Join-Path $base 'target-capture-test/debug/capture-check.exe'
$dir = Join-Path $base ('lifecycle-' + $Case + '-' + [guid]::NewGuid().ToString('N'))
$fixture = Join-Path $PSScriptRoot 'static-test.exe'
$window = Start-Process -FilePath $fixture -ArgumentList $Case -PassThru
try {
  Start-Sleep -Seconds 2
  if ($window.HasExited) { throw 'Fixture exited before capture' }
  $out = "$dir.stdout"; $err = "$dir.stderr"
  $p = Start-Process -FilePath $worker -ArgumentList @('--cpu-segments-probe','"Nexus Echo - Fuente estatica"', ('"' + $dir + '"')) -WindowStyle Hidden -RedirectStandardOutput $out -RedirectStandardError $err -PassThru
  Start-Sleep -Milliseconds 1500
  if ($p.HasExited) { throw ('Worker exited before intervention: ' + (Get-Content $err -Raw)) }
  if ($Case -eq 'kill') { Stop-Process -Id $p.Id -Force }
  if (-not $p.WaitForExit(10000)) { Stop-Process -Id $p.Id -Force; throw 'Worker failed to exit within 10 seconds' }
  $p.Refresh()
  $files = if (Test-Path $dir) { @(Get-ChildItem $dir -File | Select-Object Name,Length) } else { @() }
  [pscustomobject]@{case=$Case; exit=$p.ExitCode; stderr=(Get-Content $err -Raw); files=$files} | ConvertTo-Json -Depth 4
  if ($Case -ne 'kill' -and $p.ExitCode -eq 0) { throw 'Expected nonzero exit on window interruption' }
} finally { if (-not $window.HasExited) { Stop-Process -Id $window.Id -Force } }
