# PowerShell 7. Kill only our synthetic worker, leaving its children observable.
$ErrorActionPreference='Stop'
Add-Type -TypeDefinition @"
using System;
using System.IO;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading.Tasks;
public sealed class CrashProbeLog {
 public readonly TaskCompletionSource<int> Encoder = new(TaskCreationOptions.RunContinuationsAsynchronously);
 public readonly TaskCompletionSource<bool> Journal = new(TaskCreationOptions.RunContinuationsAsynchronously);
 public readonly Task<string> All;
 public CrashProbeLog(StreamReader reader) {
  All=Task.Run(async () => {
   var text=new StringBuilder();
   string line;
   while((line=await reader.ReadLineAsync()) != null) {
    text.AppendLine(line);
    var match=Regex.Match(line,@"^persistent_encoder=(\d+)$");
    if(match.Success) Encoder.TrySetResult(Int32.Parse(match.Groups[1].Value));
    if(line == "journaled=4") Journal.TrySetResult(true);
   }
   if(!Encoder.Task.IsCompleted) Encoder.TrySetException(new IOException("Encoder PID missing"));
   if(!Journal.Task.IsCompleted) Journal.TrySetException(new IOException("Journal notification missing"));
   return text.ToString();
  });
 }
}
"@
$worker=(Resolve-Path "$PSScriptRoot/../tmp/nexus-echo/target/release/capture-worker.exe").Path
$root=Join-Path ([IO.Path]::GetTempPath()) ("nexus-crash-"+[guid]::NewGuid().ToString('N'))
[void](New-Item -ItemType Directory $root)
$root
$title='MC-Synthetic-'+[guid]::NewGuid().ToString('N')
function Start-ProbeProcess($exe,$argv,[bool]$delayJournal=$false) {
 $info=[Diagnostics.ProcessStartInfo]::new($exe)
 $info.UseShellExecute=$false
 $info.Environment['MC_EXPERIMENTAL_ENCODER']='pipe'
 $info.Environment['MC_SYNC_MARKERS']='1'
 if($delayJournal){
  $info.Environment['MC_TRACE_COMMITS']='1'
  $info.Environment['MC_TEST_JOURNAL_DELAY_MS']='2500'
 }
 $info.CreateNoWindow=$exe -eq $worker
 $info.RedirectStandardInput=$true
 $info.RedirectStandardOutput=$true
 $info.RedirectStandardError=$true
 foreach($arg in $argv){$info.ArgumentList.Add($arg)}
 $p=[Diagnostics.Process]::Start($info)
 $log=[CrashProbeLog]::new($p.StandardError)
 $p | Add-Member -NotePropertyName errors -NotePropertyValue $log.All
 $p | Add-Member -NotePropertyName encoder -NotePropertyValue $log.Encoder.Task
 $p | Add-Member -NotePropertyName journal -NotePropertyValue $log.Journal.Task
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
 $cases=@(5850,6060,6350,6750,7020,7970 | ForEach-Object {
  [pscustomobject]@{name="$_";target=[int]$_;delayed=$false}
 }) + @([pscustomobject]@{name='journal-delay';target=6500;delayed=$true})
 $results=foreach($case in $cases){
  $target=$case.target
  $dir="$root/$($case.name)"
  $p=Start-ProbeProcess $worker @('--durable-cpu-probe',$title,$dir,'30') $case.delayed
  try {
   $anchor="$dir/anchor-00000000.json"
   while(!(Test-Path $anchor)){
    if($p.HasExited){throw $p.errors.Result}
    if(((Get-Date)-$p.StartTime).TotalSeconds -gt 15){throw 'Sin ancla'}
    Start-Sleep -Milliseconds 20
   }
   if(!$p.encoder.Wait(3000)){throw 'El codificador no informó su PID'}
   $encoderPid=$p.encoder.Result
   $encoder=[Diagnostics.Process]::GetProcessById($encoderPid)
   $verifiedEncoder=$false
   try {
    $encoderInfo=Get-CimInstance Win32_Process -Filter "ProcessId=$encoderPid"
    if(!$encoderInfo -or $encoderInfo.ParentProcessId -ne $p.Id -or
       $encoder.ProcessName -ne 'ffmpeg' -or $encoder.HasExited){
     throw 'El codificador informado no es hijo activo del worker'
    }
   $verifiedEncoder=$true
   $start=(Get-Content $anchor -Raw|ConvertFrom-Json).start_epoch_ms
   if($case.delayed -and !$p.journal.Wait(8000)){throw 'No se publicó el diario del segmento 4'}
   $remaining=$start+$target-[DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
   if($remaining -gt 0){Start-Sleep -Milliseconds $remaining}
   $before=(Get-Content "$dir/manifest.json" -Raw|ConvertFrom-Json).segments
   if($case.delayed -and ($before.Count -ne 4 -or !(Test-Path "$dir/journal.json"))){
    throw 'El cierre no ocurrió entre la publicación del diario y la del manifiesto'
   }
   if($p.HasExited){throw $p.errors.Result}
   $p.Kill()
   if(!$p.WaitForExit(3000)){throw 'No terminó el proceso'}
   $elapsed=([DateTimeOffset]$p.ExitTime).ToUnixTimeMilliseconds()-$start
   $confirmed=(Get-Content "$dir/manifest.json" -Raw|ConvertFrom-Json).segments
   if($confirmed.Count -lt $before.Count){throw 'Retroceso del manifiesto'}
   if(!$encoder.WaitForExit(5000)){throw "El codificador hijo $encoderPid sigue activo"}
   Start-Sleep -Seconds 2
   $left=@(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($p.Id)")
   if($left.Count){throw "Procesos huérfanos $($left.Name)"}
   $dest="$root/$($case.name).mp4"
   $recoveredCount=$null
   foreach($action in 'recover','export'){
    $r=Read-Media $action $dir $dest
    if($r.cut -or $r.gaps.Count -or $r.prefix.Count -lt $confirmed.Count -or $r.prefix.Count -gt $confirmed.Count+1){throw "Recuperación incompleta $target $action"}
    for($i=0;$i -lt $confirmed.Count;$i++){
     if([IO.Path]::GetFileName([string]$r.prefix[$i]) -ne $confirmed[$i].file){throw "Prefijo confirmado alterado $target $action"}
    }
    if($null -ne $recoveredCount -and $r.prefix.Count -ne $recoveredCount){throw 'Recuperación y exportación difieren'}
    $recoveredCount=$r.prefix.Count
   }
   if($case.delayed -and ($confirmed.Count -ne 4 -or $recoveredCount -ne 5)){throw 'No se recuperó el segmento adicional del diario'}
   & ffmpeg -v error -xerror -i $dest -f null -
   if($LASTEXITCODE){throw 'MP4 dañado'}
   $duration=[double](& ffprobe -v error -show_entries format=duration -of csv=p=0 $dest)
   $end=$confirmed[-1].end_ms
   if($recoveredCount -gt $confirmed.Count){
    $journal=Get-Content "$dir/journal.json" -Raw|ConvertFrom-Json
    if($journal.sequence -ne $confirmed.Count -or $journal.start_ms -ne $end -or $journal.end_ms -le $end){throw 'Intervalo de diario inválido'}
    $end=$journal.end_ms
   }
   if($LASTEXITCODE -or [math]::Abs($duration*1000-$end) -gt 150){throw 'Duración incorrecta'}
   [pscustomobject]@{case=$case.name;targetMs=$target;exitMs=$elapsed;confirmed=$confirmed.Count;recovered=$recoveredCount;endMs=$end;lostMs=$elapsed-$end;orphans=$left.Count;encoderExited=$encoder.HasExited}
   } finally {
    if($verifiedEncoder -and !$encoder.HasExited){
     $encoder.Kill()
     [void]$encoder.WaitForExit(5000)
    }
    $encoder.Dispose()
   }
  } finally {if(!$p.HasExited){$p.Kill($true)}}
 }
 $results | Format-Table
 @{workerSha256=(Get-FileHash $worker).Hash;results=$results}|ConvertTo-Json -Depth 5|Set-Content "$root/results.json"
 if($results | Where-Object {$_.lostMs -gt 3000 -or $_.lostMs -lt 0}){throw 'Cola fuera de tolerancia'}
} finally {if(!$window.HasExited){$window.Kill()}}
