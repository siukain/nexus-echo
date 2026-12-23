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
$work=Join-Path ([IO.Path]::GetTempPath()) ('nexus-resources-'+[guid]::NewGuid().ToString('N'))
[void](New-Item -ItemType Directory -Path $work)
Write-Output $work
Add-Type -Path "$PSScriptRoot/MeasuredProcess.cs"
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Collections.Generic;
public static class ResourceTree {
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern bool SetWindowText(IntPtr hwnd,string title);
 [DllImport("user32.dll")] static extern bool EnableWindow(IntPtr hwnd,bool enabled);
 [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr hwnd);
 public static void Isolate(IntPtr hwnd,bool isolate) {
  if(isolate) SetWindowText(hwnd,"Nexus Echo - Prueba sintetica en curso");
  EnableWindow(hwnd,!isolate);
  if(isolate && IsWindowEnabled(hwnd)) throw new Exception("Cannot isolate benchmark window");
 }
 [DllImport("kernel32.dll",SetLastError=true)] static extern IntPtr CreateJobObject(IntPtr security, string name);

 [DllImport("kernel32.dll",SetLastError=true)] static extern bool IsProcessInJob(IntPtr process,IntPtr job,out bool member);
 [DllImport("kernel32.dll",SetLastError=true)] static extern bool QueryInformationJobObject(IntPtr job,int kind,out Limits data,int length,IntPtr returned);
 [DllImport("kernel32.dll",SetLastError=true,EntryPoint="QueryInformationJobObject")]
 static extern bool QueryMembers(IntPtr job,int kind,[Out] byte[] data,int length,IntPtr returned);
 static IEnumerable<int> Members(byte[] buffer) {
  if(!QueryMembers(job,3,buffer,buffer.Length,IntPtr.Zero)) throw new System.ComponentModel.Win32Exception();
  int n=BitConverter.ToInt32(buffer,4);
  for(int i=0;i<n;i++) yield return BitConverter.ToInt32(buffer,8+i*IntPtr.Size);
 }
 [StructLayout(LayoutKind.Sequential)] struct Limits {
  public long processTime,jobTime;
  public uint flags;
  public UIntPtr minWS,maxWS;
  public uint active;
  public UIntPtr affinity;
  public uint priority,scheduling;
  public ulong reads,writes,other,readBytes,writeBytes,otherBytes;
  public UIntPtr processLimit,jobLimit,peakProcess,peakJob;
 }
 static IntPtr job;
 public static long ConsoleReserve {get;private set;}
 public static void Begin() {
  job=CreateJobObject(IntPtr.Zero,null);
  ConsoleReserve=0;
  if(job==IntPtr.Zero) throw new System.ComponentModel.Win32Exception();
 }
 public static IntPtr Handle => job;
 public static long Peak() {
  if(!QueryInformationJobObject(job,9,out Limits info,Marshal.SizeOf<Limits>(),IntPtr.Zero)) throw new System.ComponentModel.Win32Exception();
  return (long)info.peakJob;
 }
 public static void End() {CloseHandle(job);job=IntPtr.Zero;}
 [StructLayout(LayoutKind.Sequential)] struct Memory {
  public uint size, faults;
  public UIntPtr peakResident,resident,peakPaged,paged,peakNonPaged,nonPaged,page,peakPage,privateBytes;
 }
 [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access,bool inherit,int pid);
 [DllImport("kernel32.dll")] static extern bool GetProcessTimes(IntPtr process,out long created,out long exited,out long kernel,out long user);
 [DllImport("psapi.dll")] static extern bool GetProcessMemoryInfo(IntPtr process,ref Memory counters,uint size);
 // Read each process once. ProcessName / WorkingSet64 on fresh .NET Process
 // objects can trigger repeated system-wide process enumerations.
 public static List<object> Snapshot(int[] ids,long start,int run,string phase,long ms) {
  var rows=new List<object>();
  foreach(int pid in ids) {
   var h=OpenProcess(0x1000,false,pid);
   if(h==IntPtr.Zero) continue;
   try {
    if(!GetProcessTimes(h,out long created,out _,out long kernel,out long user) || created<start) continue;
    Memory m=new Memory();m.size=(uint)Marshal.SizeOf(m);
    if(!GetProcessMemoryInfo(h,ref m,m.size)) continue;
    rows.Add(new {run, phase, ms, pid, @private=(long)m.privateBytes,
      resident=(long)m.resident, cpu_ms=(kernel+user)/10000});
   } finally {CloseHandle(h);}
  }
  return rows;
 }
 // Independent of the GPU query. Retain one peak breakdown per phase and
 // a lifetime trace of observed descendants without buffering every frame.
 public static System.Threading.Tasks.Task Trace(string path,int[] roots,long appStart,string phase,System.Threading.CancellationToken stop) {
  return System.Threading.Tasks.Task.Run(()=>{
   var clock=System.Diagnostics.Stopwatch.StartNew();
   var seen=new Dictionary<int,long>();
   var consoles=new Dictionary<long,long>();
   var buffer=new byte[8+256*IntPtr.Size];
   long peak=0, previous=0, gap=0, count=0;
   string detail="";
   do {
    long now=clock.ElapsedMilliseconds, sum=0;
    gap=Math.Max(gap,now-previous); previous=now;
    var parts=new List<string>();
    // Query only the kernel job between periodic cross-checks of the full tree.
    foreach(int pid in count%25==0 ? Tree(roots) : Members(buffer)) {
     IntPtr h=OpenProcess(0x1000,false,pid);
     if(h==IntPtr.Zero) continue;
     try {
      if(!GetProcessTimes(h,out long created,out _,out _,out _) || created<appStart) continue;
      Memory m=new Memory(); m.size=(uint)Marshal.SizeOf(m);
      if(!GetProcessMemoryInfo(h,ref m,m.size)) continue;
      if(!IsProcessInJob(h,job,out bool member)) throw new System.ComponentModel.Win32Exception();
      if(!member) {
       // A console host can exist before Process.Start returns. Charge its
       // lifetime high-water mark in addition to the kernel's entire job peak.
       using(var p=System.Diagnostics.Process.GetProcessById(pid)) {
        if(p.ProcessName!="conhost") throw new Exception("Process outside measurement job: "+pid);
       }
       consoles.TryGetValue(created,out long old);
       consoles[created]=Math.Max(old,(long)m.peakPage);
      }
      if(!seen.ContainsKey(pid)) seen[pid]=now;
      sum+=(long)m.privateBytes;
      parts.Add(pid+"="+m.privateBytes);
     } finally {CloseHandle(h);}
    }
    if(sum>peak){peak=sum;detail=String.Join(" ",parts);}
    count++;
   } while(!stop.WaitHandle.WaitOne(10));
   if(peak==0) throw new Exception("Missing fast samples");
   long reserve=0;
   foreach(long bytes in consoles.Values) reserve+=bytes;
   ConsoleReserve=Math.Max(ConsoleReserve,reserve);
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
 if($exe -ne 'powershell.exe'){
  $measured=[MeasuredProcess]::Launch([ResourceTree]::Handle,$exe,[string[]]$arguments)
  $proc=$measured.Child
  $proc | Add-Member NoteProperty outputTask $measured.Output.ReadToEndAsync()
  $proc | Add-Member NoteProperty errorTask $measured.Error.ReadToEndAsync()
  $measured.Input.Close()
  return $proc
 }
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
 $visibleSince=$null
 do {
  if($app.HasExited){throw "GPUI cerró: $($app.errorTask.Result)"}
  $ms=$clock.ElapsedMilliseconds
  $roots=@($app.Id)
  if($child -and !$child.HasExited){$roots+=$child.Id}
  $tree=[ResourceTree]::Tree($roots)
  $rows.AddRange([ResourceTree]::Snapshot($tree,$app.StartTime.ToFileTimeUtc(),$n,$phase,$ms))
  # Read both byte counters from one performance snapshot. A completed
  # snapshot without a matching PID is distinct from a failed query.
  $snapshot=$gpuCategory.ReadCategory()
  $dedicated=$snapshot['Dedicated Usage']
  $shared=$snapshot['Shared Usage']
  if($null -eq $dedicated -or $null -eq $shared){throw 'Faltan contadores de GPU'}
  $gpuMs=$clock.ElapsedMilliseconds
  $matched=$false
  foreach($instance in $dedicated.Keys){
    if($instance -match '^pid_(\d+)_' -and $tree -contains [int]$Matches[1]){
      if($null -eq $shared[$instance]){throw 'Contador compartido incompleto'}
      $gpuRows.Add([pscustomobject]@{run=$n;phase=$phase;ms=$gpuMs;name=$instance;dedicated=$dedicated[$instance].RawValue;shared=$shared[$instance].RawValue})
      $matched=$true
    }
  }
  if(!$matched){
    $gpuRows.Add([pscustomobject]@{run=$n;phase=$phase;ms=$gpuMs;name='no-active-instance';dedicated=0;shared=0})
  }
  if($phase -eq 'startup'){
    # Keep recording startup through the first visible window and discovery.
    # A slow launch must not consume any of the separate idle interval.
    if($null -eq $visibleSince){
      $app.Refresh()
      if($app.MainWindowHandle -ne 0){
        [ResourceTree]::Isolate($app.MainWindowHandle,$true)
        $visibleSince=$clock.ElapsedMilliseconds
      }
    } elseif($ms-$visibleSince -ge 15000){break}
  }
  if($until -and $until.IsCompleted){break}
  if($child -and $child.HasExited){break}
  Start-Sleep -Milliseconds 100
 } while($clock.Elapsed.TotalSeconds -lt $end)
 if($phase -eq 'startup' -and ($null -eq $visibleSince -or $ms-$visibleSince -lt 15000)){throw 'No se completó el arranque visible'}
 if($child -and !$child.HasExited -and !$until){throw "Timeout $phase"}
 } finally {
  $cancel.Cancel()
  $trace.Wait()
  $cancel.Dispose()
  "$phase,$([ResourceTree]::Peak()),$([ResourceTree]::ConsoleReserve)" | Add-Content "$dir/job.csv"
 }
}
$bin=Join-Path $work "bin"
& node "$PSScriptRoot/package-pilot.mjs" $bin
if($LASTEXITCODE){throw "Fallo al armar el paquete"}
@{fullSeries=$FullSeries.IsPresent;markers=$Markers.IsPresent;seconds=$Seconds;idle=$Idle;runs=$Runs;native=$Native.IsPresent;resume=$Resume.IsPresent;encoder=$env:MC_EXPERIMENTAL_ENCODER;logicalCpus=[Environment]::ProcessorCount;os=[Environment]::OSVersion.VersionString;gpu=@(Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Name);cpu=@(Get-CimInstance Win32_Processor -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Name)} | ConvertTo-Json | Set-Content "$work/config.json"
$rows=[Collections.Generic.List[object]]::new()
$gpuCategory=[Diagnostics.PerformanceCounterCategory]::new('GPU Process Memory')
# Initialize Windows performance counter metadata before the measured launch.
[void]$gpuCategory.ReadCategory()
$gpuRows=[Collections.Generic.List[object]]::new()
for($n=1;$n -le $Runs;$n++){
 $dir=Join-Path $work "run$n";$env:GPUI_EVAL_PROFILE=$dir
 [void](New-Item -ItemType Directory "$dir/data/codex-notices/bin")
 Copy-Item "$server/codex-notices.exe" "$dir/data/codex-notices/bin/"
 $clock=[Diagnostics.Stopwatch]::StartNew()
 [ResourceTree]::Begin()
 $app=Start-BenchChild "$bin/nexus-echo.exe" @()
 $fixture=$null; $worker=$null
 try {
  # Include the application's asynchronous FFmpeg and FFprobe discovery
  # before starting the separate 30-second idle observation.
  Record-Phase 'startup' 90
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
    $measured=[MeasuredProcess]::Launch([ResourceTree]::Handle,"$bin/capture-worker.exe",[string[]]@())
    $worker=$measured.Child
    $stderr=$measured.Error.ReadToEndAsync()
    $measured.Input.WriteLine((@{version=1;command=$action;recording_id='synthetic';request_id='test';directory="$dir/capture";destination="$dir/final.mp4"}|ConvertTo-Json -Compress))
    $response=$measured.Output.ReadLineAsync()
    Record-Phase $action 480 $worker $response
    if(!$response.IsCompleted){throw "Timeout $action"}
    $event=$response.Result | ConvertFrom-Json
    if($event.event -notin 'recovered','exported'){throw "$action $($event.event) $($event.message)"}
    $measured.Input.Close()
    if(!$worker.WaitForExit(5000)){throw 'Worker no finalizó'}
    $worker=$null
  }
  & ffprobe -v error -show_entries format=duration -of csv=p=0 "$dir/final.mp4" | Set-Content "$dir/duration.txt"
  if($LASTEXITCODE){throw 'FFprobe falló'}
  & ffmpeg -v error -xerror -i "$dir/final.mp4" -f null -
  if($LASTEXITCODE){throw 'FFmpeg falló'}
  Record-Phase 'post' 3
 } finally {
  if(!$app.HasExited -and $app.MainWindowHandle -ne 0){[ResourceTree]::Isolate($app.MainWindowHandle,$false)}
  $rows | Export-Csv "$work/samples.csv"
  if($gpuRows.Count){$gpuRows | Export-Csv "$work/gpu.csv"}
  foreach($proc in @($worker,$fixture,$app)){if($proc -and !$proc.HasExited){[void]$proc.CloseMainWindow(); if(!$proc.WaitForExit(4000)){$proc.Kill($true)}}}
  [ResourceTree]::End()
 }
}
