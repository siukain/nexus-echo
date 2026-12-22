param([int]$Seconds=30,[int]$Idle=30,[int]$Runs=3,[switch]$Native,[switch]$MotionOnly,[switch]$Resume,[switch]$Nvenc,[switch]$PipeVideo,[switch]$Markers,[switch]$FullSeries)
$ErrorActionPreference='Stop'
$env:MC_TRACE_COMMITS='1'
if ($Seconds -lt 3 -or $Seconds -gt 600 -or $Runs -notin 1..3) {throw 'Duración o repeticiones inválidas'}
if ($FullSeries -and ($Seconds -ne 600 -or $Idle -lt 30 -or !$Markers -or !$Resume -or $MotionOnly)) {
 throw 'FullSeries requiere 600 s, reposo de 30 s o más, marcadores y reanudación'
}
$env:MC_SYNC_MARKERS=if($Markers){"1"}else{"0"}
$env:MC_EXPERIMENTAL_ENCODER=if($Nvenc -and $PipeVideo){"pipe-nvenc"}elseif($PipeVideo){"pipe"}elseif($Nvenc){"nvenc"}else{"software"}
$root=(Resolve-Path "$PSScriptRoot/..").Path
$ui=Join-Path $root 'tmp/nexus-echo'
$bin=Join-Path $ui 'target/release'
$server=Join-Path $root 'rust/app/target/release'
$work=Join-Path $root ('../resources-'+[guid]::NewGuid().ToString('N'))
[void](New-Item -ItemType Directory -Path $work)
Write-Output $work
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Collections.Generic;
public static class ResourceTree {
 [StructLayout(LayoutKind.Sequential)] struct Memory {
  public uint size, faults;
  public UIntPtr peakResident,resident,peakPaged,paged,peakNonPaged,nonPaged,page,peakPage,privateBytes;
 }
 [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access,bool inherit,int pid);
 [DllImport("kernel32.dll")] static extern bool GetProcessTimes(IntPtr process,out long created,out long exited,out long kernel,out long user);
 [DllImport("psapi.dll")] static extern bool GetProcessMemoryInfo(IntPtr process,ref Memory counters,uint size);
 // Independent of the GPU query. Retain one peak breakdown per phase and
 // a lifetime trace of observed descendants without buffering every frame.
 public static System.Threading.Tasks.Task Trace(string path,int[] roots,long appStart,string phase,System.Threading.CancellationToken stop) {
  return System.Threading.Tasks.Task.Run(()=>{
   var clock=System.Diagnostics.Stopwatch.StartNew();
   var seen=new Dictionary<int,long>();
   long peak=0, previous=0, gap=0, count=0;
   string detail="";
   do {
    long now=clock.ElapsedMilliseconds, sum=0;
    gap=Math.Max(gap,now-previous); previous=now;
    var parts=new List<string>();
    foreach(int pid in Tree(roots)) {
     IntPtr h=OpenProcess(0x1000,false,pid);
     if(h==IntPtr.Zero) continue;
     try {
      if(!GetProcessTimes(h,out long created,out _,out _,out _) || created<appStart) continue;
      Memory m=new Memory(); m.size=(uint)Marshal.SizeOf(m);
      if(!GetProcessMemoryInfo(h,ref m,m.size)) continue;
      if(!seen.ContainsKey(pid)) seen[pid]=now;
      sum+=(long)m.privateBytes;
      parts.Add(pid+"="+m.privateBytes);
     } finally {CloseHandle(h);}
    }
    if(sum>peak){peak=sum;detail=String.Join(" ",parts);}
    count++;
   } while(!stop.WaitHandle.WaitOne(10));
   if(peak==0) throw new Exception("Missing fast samples");
   System.IO.File.AppendAllText(path,phase+","+count+","+gap+","+peak+","+detail+","+String.Join(" ",seen.Keys)+Environment.NewLine);
  });
 }
 [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)] struct Entry {
 public uint size,usage,pid; public IntPtr heap; public uint module,threads,parent; public int priority; public uint flags;
 [MarshalAs(UnmanagedType.ByValTStr,SizeConst=260)] public string name;
 }
 [DllImport("kernel32.dll")] static extern IntPtr CreateToolhelp32Snapshot(uint flags,uint pid);
 [DllImport("kernel32.dll",CharSet=CharSet.Unicode)] static extern bool Process32FirstW(IntPtr snap,ref Entry e);
 [DllImport("kernel32.dll",CharSet=CharSet.Unicode)] static extern bool Process32NextW(IntPtr snap,ref Entry e);
 [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
 public static int[] Tree(int[] roots) {
  var ids=new HashSet<int>(roots); var parents=new Dictionary<int,int>();
  var created=new Dictionary<int,long>();
  long Created(int pid) {
   if(created.TryGetValue(pid,out var value)) return value;
   var handle=OpenProcess(0x1000,false,pid);
   if(handle==IntPtr.Zero) return 0;
   try {
    if(!GetProcessTimes(handle,out value,out _,out _,out _)) return 0;
    return created[pid]=value;
   } finally {CloseHandle(handle);}
  }
  var h=CreateToolhelp32Snapshot(2,0); if(h==new IntPtr(-1)) throw new Exception("Process snapshot failed");
  try { Entry e=new Entry();e.size=(uint)Marshal.SizeOf(e);
    if(!Process32FirstW(h,ref e)) throw new Exception("Missing process tree");
    do { parents[(int)e.pid]=(int)e.parent; } while(Process32NextW(h,ref e));
  } finally {CloseHandle(h);}
  // The recorded parent PID may already belong to a newer process.
  bool more; do {more=false; foreach(var p in parents) {
   if(!ids.Contains(p.Value) || ids.Contains(p.Key)) continue;
   long parent=Created(p.Value);
   if(parent>0 && Created(p.Key)>=parent && ids.Add(p.Key)) more=true;
  }}while(more);
  return new List<int>(ids).ToArray();
 }
}
"@
function Start-BenchChild($exe,$arguments) {
 $info=[Diagnostics.ProcessStartInfo]::new()
 $info.FileName=$exe; $info.UseShellExecute=$false; $info.CreateNoWindow=$true
 $info.RedirectStandardInput=$true; $info.RedirectStandardOutput=$true; $info.RedirectStandardError=$true
 foreach($item in $arguments){$info.ArgumentList.Add([string]$item)}
 $proc=[Diagnostics.Process]::Start($info)
 $proc | Add-Member NoteProperty outputTask $proc.StandardOutput.ReadToEndAsync()
 $proc | Add-Member NoteProperty errorTask $proc.StandardError.ReadToEndAsync()
 return $proc
}
$mode=if($Native){'--durable-probe'}else{'--durable-cpu-probe'}
function Start-SyntheticWindow {
  $script:title='MC-Synthetic-'+[guid]::NewGuid().ToString('N')
  $static=if($MotionOnly){0}else{[math]::Min(30,[int]($Seconds/2))+2}
  $script:fixture=Start-BenchChild 'powershell.exe' @('-NoProfile','-STA','-File',"$PSScriptRoot/benchmark-source.ps1",$title,$static)
  for($i=0;$i -lt 80;$i++){Start-Sleep -Milliseconds 100;$fixture.Refresh();if($fixture.HasExited){throw $fixture.errorTask.Result};if($fixture.MainWindowTitle -eq $title){break}}
  if($fixture.MainWindowTitle -ne $title){throw 'Ventana de prueba ausente'}
}
function Record-Phase($phase,$duration,$child=$null,$until=$null) {
 $cancel=[Threading.CancellationTokenSource]::new()
 $ids=@($app.Id)
 if($child){$ids+=$child.Id}
 $trace=[ResourceTree]::Trace("$dir/trace.csv",$ids,$app.StartTime.ToFileTimeUtc(),$phase,$cancel.Token)
 try {
 $end=$clock.Elapsed.TotalSeconds+$duration
 do {
  if($app.HasExited){throw "GPUI cerró: $($app.errorTask.Result)"}
  $ms=$clock.ElapsedMilliseconds
  $roots=@($app.Id)
  if($child -and !$child.HasExited){$roots+=$child.Id}
  $tree=[ResourceTree]::Tree($roots)
  foreach($idNumber in $tree){
    try {
     $p=[Diagnostics.Process]::GetProcessById($idNumber)
     if ($p.ProcessName -notin @("nexus-echo","pilot","codex-notices","capture-worker","ffmpeg","ffprobe","ffplay","conhost","node") -or ($roots -notcontains $idNumber -and $p.StartTime -lt $app.StartTime)){$p.Dispose();continue}
     $row=[pscustomobject]@{run=$n;phase=$phase;ms=$ms;pid=$p.Id;name=$p.ProcessName;private=$p.PrivateMemorySize64;resident=$p.WorkingSet64;cpu_ms=[math]::Round($p.TotalProcessorTime.TotalMilliseconds)}
     $rows.Add($row);$p.Dispose()
    } catch [ArgumentException] {} catch [InvalidOperationException] {}
  }
  if($ms -ge $script:nextGpu){
    $script:nextGpu=$ms+1000
    try {
      $gpu=Get-CimInstance -ClassName Win32_PerfFormattedData_GPUPerformanceCounters_GPUProcessMemory -ErrorAction Stop
      foreach($g in $gpu){if($g.Name -match '^pid_(\d+)_' -and $tree -contains [int]$Matches[1]){$gpuRows.Add([pscustomobject]@{run=$n;phase=$phase;ms=$ms;name=$g.Name;dedicated=$g.DedicatedUsage;shared=$g.SharedUsage})}}
    } catch {$script:nextGpu=[long]::MaxValue}
  }
  if($until -and $until.IsCompleted){break}
  if($child -and $child.HasExited){break}
  Start-Sleep -Milliseconds 45
 } while($clock.Elapsed.TotalSeconds -lt $end)
 if($child -and !$child.HasExited -and !$until){throw "Timeout $phase"}
 } finally {
  $cancel.Cancel()
  $trace.Wait()
  $cancel.Dispose()
 }
}
$bin=Join-Path $work "bin"
& node "$PSScriptRoot/package-pilot.mjs" $bin
if($LASTEXITCODE){throw "Fallo al armar el paquete"}
@{fullSeries=$FullSeries.IsPresent;markers=$Markers.IsPresent;seconds=$Seconds;idle=$Idle;runs=$Runs;native=$Native.IsPresent;resume=$Resume.IsPresent;encoder=$env:MC_EXPERIMENTAL_ENCODER;logicalCpus=[Environment]::ProcessorCount;os=[Environment]::OSVersion.VersionString;gpu=@(Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Name);cpu=@(Get-CimInstance Win32_Processor -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Name)} | ConvertTo-Json | Set-Content "$work/config.json"
$rows=[Collections.Generic.List[object]]::new()
$gpuRows=[Collections.Generic.List[object]]::new()
for($n=1;$n -le $Runs;$n++){
 $dir=Join-Path $work "run$n";$env:GPUI_EVAL_PROFILE=$dir
 [void](New-Item -ItemType Directory "$dir/data/codex-notices/bin")
 Copy-Item "$server/codex-notices.exe" "$dir/data/codex-notices/bin/"
 $script:nextGpu=0
 $clock=[Diagnostics.Stopwatch]::StartNew()
 $app=Start-BenchChild "$bin/nexus-echo.exe" @()
 $fixture=$null; $worker=$null
 try {
  Record-Phase 'startup' 5
  $app.Refresh(); if($app.MainWindowHandle -eq 0){throw 'No hay ventana GPUI visible'}
  Record-Phase 'idle' $Idle
  if ($FullSeries) {
    # Use a separate fixture so the pulse timer cannot animate the static interval.
    $env:MC_SYNC_MARKERS='0'
    Start-SyntheticWindow

    $worker=Start-BenchChild "$bin/capture-worker.exe" @($mode,$title,"$dir/static-motion",64)
    Record-Phase 'static-motion' 89 $worker
    $worker.errorTask.Result | Set-Content "$dir/static-motion.log"
    if($worker.ExitCode -ne 0){throw $worker.errorTask.Result}
    $worker=$null
    [void]$fixture.CloseMainWindow()
    if(!$fixture.WaitForExit(4000)){throw 'La ventana de prueba no se cerró'}
    $fixture=$null
    $env:MC_SYNC_MARKERS='1'
  }
  Start-SyntheticWindow

  $worker=Start-BenchChild "$bin/capture-worker.exe" @($mode,$title,"$dir/capture",$Seconds)
  Record-Phase 'capture' ($Seconds+25) $worker
  $worker.errorTask.Result | Set-Content "$dir/capture.log"
  if($worker.ExitCode -ne 0){throw ($worker.errorTask.Result | Select-Object -Last 1)}
  $worker=$null
  if($Resume) {
    $before=Get-Content "$dir/capture/manifest.json" -Raw | ConvertFrom-Json
    Record-Phase "paused" 3
    $worker=Start-BenchChild "$bin/capture-worker.exe" @("--durable-resume-probe",$title,"$dir/capture",6)
    Record-Phase "resumed" 180 $worker
    $worker.errorTask.Result | Set-Content "$dir/resume.log"
    if($worker.ExitCode -ne 0){throw $worker.errorTask.Result}
    $after=Get-Content "$dir/capture/manifest.json" -Raw | ConvertFrom-Json
    $next=$after.segments[$before.segments.Count]
    if(!$next -or $next.start_ms -ne $before.segments[-1].end_ms){throw "Discontinuidad tras pausa"}
    $a=Get-Content ("$dir/capture/anchor-{0:D8}.json" -f [int]$before.segments[-1].sequence) -Raw|ConvertFrom-Json
    $b=Get-Content ("$dir/capture/anchor-{0:D8}.json" -f [int]$next.sequence) -Raw|ConvertFrom-Json
    if($b.start_epoch_ms-$a.end_epoch_ms -lt 2800){throw "Pausa sin separación temporal"}
    $worker=$null
  }
  foreach($action in 'recover','export'){
    $info=[Diagnostics.ProcessStartInfo]::new("$bin/capture-worker.exe")
    $info.UseShellExecute=$false; $info.CreateNoWindow=$true
    $info.RedirectStandardInput=$true; $info.RedirectStandardOutput=$true
    $worker=[Diagnostics.Process]::Start($info)
    $worker.StandardInput.WriteLine((@{version=1;command=$action;recording_id='synthetic';request_id='test';directory="$dir/capture";destination="$dir/final.mp4"}|ConvertTo-Json -Compress))
    $response=$worker.StandardOutput.ReadLineAsync()
    Record-Phase $action 480 $worker $response
    if(!$response.IsCompleted){throw "Timeout $action"}
    $event=$response.Result | ConvertFrom-Json
    if($event.event -notin 'recovered','exported'){throw "$action $($event.event) $($event.message)"}
    $worker.StandardInput.Close()
    if(!$worker.WaitForExit(5000)){throw 'Worker no finalizó'}
    $worker=$null
  }
  & ffprobe -v error -show_entries format=duration -of csv=p=0 "$dir/final.mp4" | Set-Content "$dir/duration.txt"
  if($LASTEXITCODE){throw 'FFprobe falló'}
  & ffmpeg -v error -xerror -i "$dir/final.mp4" -f null -
  if($LASTEXITCODE){throw 'FFmpeg falló'}
  Record-Phase 'post' 3
 } finally {
  $rows | Export-Csv "$work/samples.csv"
  if($gpuRows.Count){$gpuRows | Export-Csv "$work/gpu.csv"}
  foreach($proc in @($worker,$fixture,$app)){if($proc -and !$proc.HasExited){[void]$proc.CloseMainWindow(); if(!$proc.WaitForExit(4000)){$proc.Kill($true)}}}
 }
}






