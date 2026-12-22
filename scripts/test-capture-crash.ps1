# PowerShell 7. Kill only our synthetic worker, leaving its children observable.
$ErrorActionPreference='Stop'
$worker=(Resolve-Path "$PSScriptRoot/../tmp/nexus-echo/target/release/capture-worker.exe").Path
$root=Join-Path ([IO.Path]::GetTempPath()) ("nexus-crash-"+[guid]::NewGuid().ToString('N'))
[void](New-Item -ItemType Directory $root)
$root
$title='MC-Synthetic-'+[guid]::NewGuid().ToString('N')
function Start-ProbeProcess($exe,$argv) {
 $info=[Diagnostics.ProcessStartInfo]::new($exe)
 $info.UseShellExecute=$false
 $info.Environment['MC_EXPERIMENTAL_ENCODER']='pipe'
 $info.Environment['MC_SYNC_MARKERS']='1'
 $info.CreateNoWindow=$exe -eq $worker
 $info.RedirectStandardInput=$true
 $info.RedirectStandardOutput=$true
 $info.RedirectStandardError=$true
 foreach($arg in $argv){$info.ArgumentList.Add($arg)}
 $p=[Diagnostics.Process]::Start($info)
 $p | Add-Member -NotePropertyName errors -NotePropertyValue $p.StandardError.ReadToEndAsync()
 return $p
}
function Read-Media($action,$dir,$dest) {
 $p=Start-ProbeProcess $worker @()
 try {
  $p.StandardInput.WriteLine((@{version=1;command=$action;recording_id='synthetic';request_id=$action;directory=$dir;destination=$dest}|ConvertTo-Json -Compress))
  $line=$p.StandardOutput.ReadLineAsync()
  if(!$line.Wait(30000)){throw "Timeout $action"}
  $p.StandardInput.Close()
  if(!$p.WaitForExit(5000) -or $p.ExitCode){throw "Error $action"}
  $reply=$line.Result|ConvertFrom-Json
  if($reply.event -ne ($action+'ed')){throw $line.Result}
  return $reply.recovery
 } finally {if(!$p.HasExited){$p.Kill($true)}}
}
$window=Start-ProbeProcess powershell.exe @('-NoProfile','-STA','-File',"$PSScriptRoot/benchmark-source.ps1",$title,'0')
try {
 for($i=0;$i -lt 100;$i++){
  Start-Sleep -Milliseconds 100
  $window.Refresh()
  if($window.MainWindowTitle -eq $title){break}
 }
 if($window.MainWindowTitle -ne $title){throw 'Ventana ausente'}
 $results=foreach($target in 5850,6060,6350,6750,7020,7970){
  $dir="$root/$target"
  $p=Start-ProbeProcess $worker @('--durable-cpu-probe',$title,$dir,'30')
  try {
   $anchor="$dir/anchor-00000000.json"
   while(!(Test-Path $anchor)){
    if($p.HasExited){throw $p.errors.Result}
    if(((Get-Date)-$p.StartTime).TotalSeconds -gt 15){throw 'Sin ancla'}
    Start-Sleep -Milliseconds 20
   }
   $start=(Get-Content $anchor -Raw|ConvertFrom-Json).start_epoch_ms
   $remaining=$start+$target-[DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
   if($remaining -gt 0){Start-Sleep -Milliseconds $remaining}
   $before=(Get-Content "$dir/manifest.json" -Raw|ConvertFrom-Json).segments
   if($p.HasExited){throw $p.errors.Result}
   $p.Kill()
   if(!$p.WaitForExit(3000)){throw 'No terminó el proceso'}
   $elapsed=([DateTimeOffset]$p.ExitTime).ToUnixTimeMilliseconds()-$start
   $confirmed=(Get-Content "$dir/manifest.json" -Raw|ConvertFrom-Json).segments
   if($confirmed.Count -lt $before.Count){throw 'Retroceso del manifiesto'}
   Start-Sleep -Seconds 2
   $left=@(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($p.Id)")
   if($left.Count){throw "Procesos huérfanos $($left.Name)"}
   $dest="$root/$target.mp4"
   foreach($action in 'recover','export'){
    $r=Read-Media $action $dir $dest
    if($r.cut -or $r.gaps.Count -or $r.prefix.Count -ne $confirmed.Count){throw "Recuperación incompleta $target $action"}
   }
   & ffmpeg -v error -xerror -i $dest -f null -
   if($LASTEXITCODE){throw 'MP4 dañado'}
   $duration=[double](& ffprobe -v error -show_entries format=duration -of csv=p=0 $dest)
   $end=$confirmed[-1].end_ms
   if($LASTEXITCODE -or [math]::Abs($duration*1000-$end) -gt 150){throw 'Duración incorrecta'}
   [pscustomobject]@{targetMs=$target;exitMs=$elapsed;confirmed=$confirmed.Count;recovered=$r.prefix.Count;endMs=$end;lostMs=$elapsed-$end;orphans=$left.Count}
  } finally {if(!$p.HasExited){$p.Kill($true)}}
 }
 $results | Format-Table
 @{workerSha256=(Get-FileHash $worker).Hash;results=$results}|ConvertTo-Json -Depth 5|Set-Content "$root/results.json"
 if($results | Where-Object {$_.lostMs -gt 3000 -or $_.lostMs -lt 0}){throw 'Cola fuera de tolerancia'}
} finally {if(!$window.HasExited){$window.Kill()}}
