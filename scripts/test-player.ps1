param([ValidateSet('en','es')][string]$Language='es')
$ErrorActionPreference="Stop"
$dir=Join-Path $PSScriptRoot ("../../player-check-"+[guid]::NewGuid().ToString("N"))
[void](New-Item -ItemType Directory -Path $dir)
$video=Join-Path $dir "silent.mp4"
ffmpeg -v error -f lavfi -i "testsrc2=size=160x90:rate=5" -t 1464 -an -pix_fmt yuv420p -c:v libx264 -preset ultrafast -g 5 -n $video
if($LASTEXITCODE){throw 'Video sintético inválido'}
$si=[Diagnostics.ProcessStartInfo]::new("powershell.exe")
$si.CreateNoWindow=$true;$si.UseShellExecute=$false
$si.RedirectStandardOutput=$true;$si.RedirectStandardError=$true
foreach($arg in @("-NoProfile","-STA","-File","$PSScriptRoot/../tmp/nexus-echo/review-player.ps1","-VideoPath",$video,"-StartMs","1458000","-Language",$Language)){$si.ArgumentList.Add($arg)}
$proc=[Diagnostics.Process]::Start($si)
try{
 $positions=@()
 $end=[DateTime]::UtcNow.AddSeconds(15)
 while(!$proc.HasExited -and [DateTime]::UtcNow -lt $end -and $positions.Count -lt 5){
   $task=$proc.StandardOutput.ReadLineAsync()
   if(!$task.Wait(8000)){break}
   if($task.Result -eq "ERROR"){throw "MediaFailed"}
   if($task.Result -match '^\d+$'){$positions+=[long]$task.Result}
 }
 $positions | ConvertTo-Json | Set-Content "$dir/positions.json"
 Write-Output "Position ms: $positions"
 if($proc.HasExited){Write-Output $proc.StandardError.ReadToEnd()}
 if($positions.Count -lt 3 -or [Math]::Abs($positions[0]-1458000) -gt 500 -or $positions[-1] -le $positions[0]){throw 'No se acredita navegación a 24:18'}
}finally{
 if(!$proc.HasExited){[void]$proc.CloseMainWindow(); if(!$proc.WaitForExit(3000)){$proc.Kill($true)}}
}


