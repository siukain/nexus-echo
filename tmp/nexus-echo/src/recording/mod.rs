use std::{fs::{self, OpenOptions}, io::{self, Write}, path::{Path, PathBuf}, process::Command};
use serde_json::{json, Value};

fn err(s: impl ToString) -> io::Error { io::Error::other(s.to_string()) }
#[cfg(windows)]
fn publish(a: &Path, b: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name="kernel32")] unsafe extern "system" { fn MoveFileExW(a: *const u16, b: *const u16, flags: u32) -> i32; }
    let a: Vec<u16> = a.as_os_str().encode_wide().chain(Some(0)).collect();
    let b: Vec<u16> = b.as_os_str().encode_wide().chain(Some(0)).collect();
    if unsafe { MoveFileExW(a.as_ptr(), b.as_ptr(), 1 | 8) } == 0 { return Err(io::Error::last_os_error()); } Ok(())
}
#[cfg(not(windows))]
fn publish(a: &Path, b: &Path) -> io::Result<()> { fs::rename(a,b) }
mod live_mp4;
mod journal;
fn probe(p: &Path) -> io::Result<Value> {
    probe_segment(p, None)
}
fn probe_segment(p: &Path, expected_ms: Option<u64>) -> io::Result<Value> {
    let mut command = Command::new("ffprobe");
    #[cfg(windows)] {
        use std::os::windows::process::CommandExt;
        // Keep redirected stdout usable through Windows launchers (including Chocolatey).
        command.creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0);
    }
    let out = command.args(["-v","error","-show_data_hash","sha256","-show_entries","stream=start_time,duration,codec_name,codec_type,profile,width,height,pix_fmt,sample_rate,channels,channel_layout,time_base,extradata_size,extradata_hash","-of","json"]).arg(p).output()?;
    if !out.status.success() { return Err(err(String::from_utf8_lossy(&out.stderr))); }
    let v: Value = serde_json::from_slice(&out.stdout).map_err(err)?;
    let streams = v["streams"].as_array().ok_or_else(|| err("missing streams"))?;
    if !streams.iter().any(|s| s["codec_name"] == "h264" && s["codec_type"] == "video") || !streams.iter().any(|s| s["codec_name"] == "aac" && s["codec_type"] == "audio") { return Err(err("expected H.264 video and AAC audio")); }
    if let Some(ms) = expected_ms {
        verify_duration(streams, ms)?;
    }
    // Timing varies between segments and must not affect codec compatibility.
    let mut profile = v["streams"].clone();
    for stream in profile.as_array_mut().unwrap() {
        let fields = stream.as_object_mut().ok_or_else(|| err("invalid stream"))?;
        fields.remove("start_time");
        fields.remove("duration");
    }
    Ok(profile)
}
fn verify_duration(streams: &[Value], expected_ms: u64) -> io::Result<()> {
    let timing = |kind: &str| -> io::Result<(f64, f64)> {
        let stream = streams.iter().find(|s| s["codec_type"] == kind).ok_or_else(|| io::Error::other("Falta pista"))?;
        let parse = |name: &str| -> io::Result<f64> {
            let n: f64 = stream[name].as_str().ok_or_else(|| io::Error::other("Falta marca temporal"))?.parse().map_err(io::Error::other)?;
            if !n.is_finite() || n < 0.0 { return Err(io::Error::other("Marca temporal inválida")); } Ok(n)
        };
        Ok((parse("start_time")?, parse("duration")?))
    };
    let (vs, vd) = timing("video")?; let (as_, ad) = timing("audio")?;
    let expected = expected_ms as f64 / 1000.0;
    if (vs-as_).abs() > 0.150 || ((vs+vd)-(as_+ad)).abs() > 0.150 || (vd-expected).abs() > 0.150 || (ad-expected).abs() > 0.150 {
        return Err(io::Error::other("Duración o sincronía del segmento fuera de tolerancia"));
    }
    Ok(())
}

pub fn commit(dir: &Path, temporary: &Path, start_ms: u64, end_ms: u64) -> io::Result<u64> {
    commit_inner(dir, temporary, start_ms, end_ms, None)
}
// Per recording, never shared across sessions. A resumed recording starts
// with a cold cache. Recovery and export still inspect every segment.
#[derive(Default)]
pub struct StreamReference {
    persistent: bool,
    cached: Option<(PathBuf, u64, std::time::SystemTime, Value)>,
    pub journaled_at: Option<std::time::Instant>,
}
impl StreamReference {
    pub fn new(persistent:bool)->Self{Self{persistent,..Self::default()}}

    fn matches(&mut self, first: &Path, current: &Value) -> io::Result<bool> {
        let metadata = first.metadata()?;
        let modified = metadata.modified()?;
        if let Some((path, size, stamp, profile)) = &self.cached {
            if path == first && *size == metadata.len() && *stamp == modified {
                return Ok(profile == current);
            }
        }
        let profile = if self.persistent {live_mp4::inspect(first,None)?}else{probe(first)?};
        let matches = &profile == current;
        self.cached = Some((first.to_owned(), metadata.len(), modified, profile));
        Ok(matches)
    }
    #[cfg(windows)]
    pub fn commit_timed(&mut self, dir: &Path, temporary: &Path, start_ms: u64, end_ms: u64) -> io::Result<u64> {
        self.journaled_at = None;
        commit_inner(dir, temporary, start_ms, end_ms, Some(self))
    }
}
fn commit_inner(dir: &Path, temporary: &Path, start_ms: u64, end_ms: u64, mut reference: Option<&mut StreamReference>) -> io::Result<u64> {
    fs::create_dir_all(dir)?;
    if end_ms <= start_ms { return Err(err("invalid interval")); }
    let persistent=reference.as_ref().is_some_and(|r|r.persistent);
    let profile=if persistent {
        live_mp4::inspect(temporary,Some(end_ms-start_ms))?
    } else {probe_segment(temporary, reference.is_some().then_some(end_ms - start_ms))?};
    let mut manifest = load(dir)?;
    let existing = manifest["segments"].as_array().ok_or_else(|| err("invalid manifest"))?; for (i, segment) in existing.iter().enumerate() { let name=format!("segment-{i:08}.mp4"); if segment["sequence"].as_u64()!=Some(i as u64) || segment["file"]!=name || segment["start_ms"].as_u64().is_none() || segment["end_ms"].as_u64().is_none() || segment["size"].as_u64().is_none() { return Err(err("invalid manifest segment")); } }
    if !existing.is_empty() {
        let first = dir.join("segment-00000000.mp4");
        let matches = match reference.as_deref_mut() {
            Some(cache) => cache.matches(&first, &profile)?,
            None => probe(&first)? == profile,
        };
        if !matches { return Err(err("incompatible stream parameters")); }
    }
    let segments = manifest["segments"].as_array_mut().ok_or_else(|| err("invalid manifest"))?;
    if let Some(last) = segments.last() { if last["end_ms"].as_u64() != Some(start_ms) { return Err(err("non-contiguous interval")); } }
    let seq = segments.len() as u64;
    let name = format!("segment-{seq:08}.mp4");
    let target = dir.join(&name);
    if target.exists() { return Err(err("segment already exists")); }
    if persistent {
        journal::write(dir, temporary, seq, start_ms, end_ms)?;
        if let Some(reference) = reference.as_deref_mut() { reference.journaled_at=Some(std::time::Instant::now()); }
        if std::env::var_os("MC_TRACE_COMMITS").is_some() {
            eprintln!("journaled={seq}");
            if seq==4 {
                if let Some(delay)=std::env::var("MC_TEST_JOURNAL_DELAY_MS").ok().and_then(|v|v.parse::<u64>().ok()).filter(|v|*v<=5000) {
                    std::thread::sleep(std::time::Duration::from_millis(delay));
                }
            }
        }
    }
    OpenOptions::new().write(true).open(temporary)?.sync_all()?;
    fs::rename(temporary, &target)?; test_checkpoint("segment");
    let size = fs::metadata(&target)?.len();
    segments.push(json!({"sequence":seq,"file":name,"start_ms":start_ms,"end_ms":end_ms,"size":size}));
    if persistent { segments[seq as usize]["video_clock"]=json!(true); }
    let temp = dir.join("manifest.tmp");
    if cfg!(test) && std::env::var_os("RECORDING_FAIL_MANIFEST_WRITE").is_some() { return Err(io::Error::new(io::ErrorKind::StorageFull, "injected disk full")); } let mut f = OpenOptions::new().create(true).truncate(true).write(true).open(&temp)?;
    // Avoid a syscall for each JSON token as the recording grows.
    let mut buffered = io::BufWriter::with_capacity(128 * 1024, &mut f);
    serde_json::to_writer(&mut buffered, &manifest).map_err(err)?;
    buffered.write_all(b"\n")?;
    buffered.flush()?;
    drop(buffered);
    f.sync_all()?;
    drop(f);
    test_checkpoint("manifest_temp"); publish(&temp, &dir.join("manifest.json"))?; test_checkpoint("manifest_published");
    if persistent { let _ = fs::remove_file(dir.join("journal.json")); }
    Ok(seq)
}
#[cfg(test)]
fn test_checkpoint(stage: &str) { if std::env::var("RECORDING_CHECKPOINT").ok().as_deref() == Some(stage) { std::process::abort(); } }
#[cfg(not(test))]
fn test_checkpoint(_: &str) {}
pub fn record_discontinuities(dir: &Path, items: &[(u64, u64)]) -> io::Result<()> {
    if items.is_empty() { return Ok(()); }
    fs::create_dir_all(dir)?;
    let mut manifest = load(dir)?;
    let obj=manifest.as_object_mut().ok_or_else(|| err("invalid manifest"))?;
    let entries=obj.entry("discontinuities").or_insert_with(|| json!([])).as_array_mut().ok_or_else(|| err("invalid discontinuities"))?;
    for &(timestamp_100ns, device_index) in items { entries.push(json!({"timestamp_100ns":timestamp_100ns,"device_index":device_index})); }
    let temp=dir.join("manifest.tmp");
    let mut file=OpenOptions::new().create(true).truncate(true).write(true).open(&temp)?;
    serde_json::to_writer(&mut file,&manifest).map_err(err)?; file.write_all(b"\n")?; file.sync_all()?; drop(file);
    publish(&temp,&dir.join("manifest.json"))
}
fn load(dir: &Path) -> io::Result<Value> {
    match fs::read(dir.join("manifest.json")) { Ok(b) => { let v: Value = serde_json::from_slice(&b).map_err(err)?; if v["version"] != 1 || v["format"] != "mp4-h264-aac" || !v["segments"].is_array() { return Err(err("invalid manifest")); } Ok(v) }, Err(e) if e.kind()==io::ErrorKind::NotFound => Ok(json!({"version":1,"format":"mp4-h264-aac","segments":[]})), Err(e)=>Err(e) }
}
/// Reanudar solo un prefijo íntegro y confirmado; jamás sobrescribir archivos recuperables.
pub fn resume_position(dir: &Path) -> io::Result<u64> {
    let recovery = recover(dir)?;
    if recovery.cut.is_some() || !recovery.orphans.is_empty() || !recovery.incomplete.is_empty() || recovery.prefix.is_empty() {
        return Err(err("La grabación requiere recuperación antes de reanudar"));
    }
    let mut manifest = load(dir)?;
    let segments=manifest["segments"].as_array_mut().ok_or_else(||err("invalid manifest"))?;
    if recovery.prefix.len() > segments.len() {
        let previous=segments.last().and_then(|s|s["end_ms"].as_u64());
        let (source,entry)=journal::read(dir,segments.len(),previous,None)?.ok_or_else(||err("missing journal"))?;
        let destination=dir.join(entry["file"].as_str().ok_or_else(||err("invalid journal name"))?);
        OpenOptions::new().write(true).open(&source)?.sync_all()?;
        if source!=destination { fs::rename(&source,&destination)?; }
        segments.push(entry);
        let temp=dir.join("manifest.tmp");
        let mut file=OpenOptions::new().create(true).truncate(true).write(true).open(&temp)?;
        file.write_all(&serde_json::to_vec(&manifest).map_err(err)?)?;
        file.sync_all()?;
        drop(file);
        publish(&temp,&dir.join("manifest.json"))?;
        let _=fs::remove_file(dir.join("journal.json"));
    }
    manifest["segments"].as_array().and_then(|segments| segments.last())
        .and_then(|segment| segment["end_ms"].as_u64())
        .ok_or_else(|| err("Falta el tiempo del último segmento"))
}
pub struct Recovery { pub prefix: Vec<PathBuf>, pub cut: Option<String>, pub orphans: Vec<PathBuf>, pub incomplete: Vec<PathBuf>, pub gaps: Vec<(u64,u64)> }
pub fn recover(dir: &Path) -> io::Result<Recovery> {
    recover_cancelable(dir, &std::sync::atomic::AtomicBool::new(false))
}
pub fn recover_cancelable(dir: &Path, cancelled: &std::sync::atomic::AtomicBool) -> io::Result<Recovery> {
    let check = || if cancelled.load(std::sync::atomic::Ordering::Acquire) { Err(io::Error::new(io::ErrorKind::Interrupted, "recovery cancelled")) } else { Ok(()) };
    check()?;
    let m = load(dir)?; let segments = m["segments"].as_array().unwrap();
    let mut r = Recovery { prefix:vec![],cut:None,orphans:vec![],incomplete:vec![],gaps:vec![] }; let mut previous = None; let mut profile: Option<Value> = None;
    for (i,s) in segments.iter().enumerate() {
        check()?;
        let name = format!("segment-{i:08}.mp4"); let p = dir.join(&name);
        let start=s["start_ms"].as_u64(); let end=s["end_ms"].as_u64();
        if s["sequence"].as_u64()!=Some(i as u64) || s["file"]!=name || start.is_none() || end.is_none() || end<=start || previous.is_some_and(|x| start.unwrap()<x) || fs::metadata(&p).map(|m| Some(m.len())!=s["size"].as_u64()).unwrap_or(true) { r.cut=Some(format!("invalid segment {i}")); break; }
        if let Some(x)=previous { if start.unwrap()>x { r.gaps.push((x,start.unwrap())); r.cut=Some(format!("gap before segment {i}")); break; } }
        let current=match probe(&p) { Ok(v)=>v, Err(e) if e.kind()!=io::ErrorKind::Other=>return Err(e), Err(_)=>{ r.cut=Some(format!("invalid segment {i}")); break; } }; if profile.as_ref().is_some_and(|v| *v != current) { r.cut=Some(format!("incompatible segment {i}")); break; } profile=Some(current); previous=end; r.prefix.push(p);
    }
    let mut journal_path = None;
    if r.cut.is_none() {
        match journal::read(dir,segments.len(),previous,profile.as_ref()) {
            Ok(Some((path,_)))=>{journal_path=Some(path.clone());r.prefix.push(path);}
            Ok(None)=>{},
            Err(e)=>r.cut=Some(format!("invalid journal: {e}")),
        }
    }
    if dir.exists() { for entry in fs::read_dir(dir)? { let p=entry?.path(); let name=p.file_name().unwrap().to_string_lossy(); if journal_path.as_ref()==Some(&p) {continue;} if name.ends_with(".tmp") { r.incomplete.push(p); } else if name.starts_with("segment-") && name.ends_with(".mp4") && !segments.iter().any(|s| s["file"].as_str()==Some(&name)) { r.orphans.push(p); } } }
    r.orphans.sort(); r.incomplete.sort(); check()?; Ok(r)
}
pub fn export(dir: &Path, destination: &Path) -> io::Result<Recovery> {
    export_cancelable(dir, destination, &std::sync::atomic::AtomicBool::new(false))
}
/// Experimental salvage of an uncommitted fragmented MP4. The input is never
/// changed; success confirms only that ffprobe recognizes H.264/AAC, not that
/// all samples decode or that a particular duration was durably committed.
pub fn salvage_fragmented_mp4(source: &Path, destination: &Path) -> io::Result<()> {
    salvage_fragmented_mp4_cancelable(source, destination, &std::sync::atomic::AtomicBool::new(false))
}
pub fn salvage_fragmented_mp4_cancelable(source: &Path, destination: &Path, cancelled: &std::sync::atomic::AtomicBool) -> io::Result<()> {
    let check = || if cancelled.load(std::sync::atomic::Ordering::Acquire) { Err(io::Error::new(io::ErrorKind::Interrupted, "salvage cancelled")) } else { Ok(()) };
    check()?;
    let source = fs::canonicalize(source)?;
    let parent = destination.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let parent = fs::canonicalize(parent)?;
    let name = destination.file_name().ok_or_else(|| err("invalid destination"))?;
    let resolved = if destination.exists() { fs::canonicalize(destination)? } else { parent.join(name) };
    if source == resolved { return Err(err("destination must differ from source")); }
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(err)?.as_nanos();
    let temp = parent.join(format!(".salvage-{}-{nonce}.mp4",std::process::id()));
    let result = (|| {
        probe(&source)?;
        check()?;
        let mut child = Command::new("ffmpeg").args(["-v","error","-nostdin","-i"]).arg(&source).args(["-map","0:v:0","-map","0:a:0","-c","copy","-f","mp4","-n"]).arg(&temp).stderr(std::process::Stdio::null()).spawn()?;
        let status=loop { if let Err(e)=check() { let _=child.kill(); let _=child.wait(); return Err(e); } match child.try_wait() { Ok(Some(status))=>break status, Ok(None)=>{}, Err(e)=>{ let _=child.kill(); let _=child.wait(); return Err(e); } } std::thread::sleep(std::time::Duration::from_millis(20)); };
        if !status.success() { return Err(err(format!("ffmpeg failed: {status}"))); }
        check()?;
        probe(&temp)?;
        OpenOptions::new().write(true).open(&temp)?.sync_all()?;
        check()?;
        publish(&temp,destination)
    })();
    let _ = fs::remove_file(&temp);
    result
}
/// Cancellation is cooperative. The final cancellation check precedes atomic publication;
/// publication is the point of no return. A cancellation racing with it can still succeed.
/// Once published, this function returns success rather than reporting cancellation.
pub fn export_cancelable(dir: &Path, destination: &Path, cancelled: &std::sync::atomic::AtomicBool) -> io::Result<Recovery> {
    let check = || if cancelled.load(std::sync::atomic::Ordering::Acquire) { Err(io::Error::new(io::ErrorKind::Interrupted, "export cancelled")) } else { Ok(()) };
    check()?;
    let r=recover_cancelable(dir,cancelled)?; let recording_dir=fs::canonicalize(dir)?; let destination_parent=destination.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")); let destination_name=destination.file_name().ok_or_else(|| err("invalid destination"))?; let resolved_destination=if destination.exists() { fs::canonicalize(destination)? } else { fs::canonicalize(destination_parent)?.join(destination_name) }; if resolved_destination.starts_with(&recording_dir) { return Err(err("destination must be outside recording directory")); } if r.prefix.is_empty() { return Err(err("no valid continuous prefix")); }
    let parent=destination.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let nonce=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(err)?.as_nanos();
    let list=parent.join(format!(".recording-{nonce}.concat")); let temp=parent.join(format!(".recording-{nonce}.mp4")); let diagnostic=parent.join(format!(".recording-{nonce}.stderr"));
    let result=(|| { let mut f=OpenOptions::new().write(true).create_new(true).open(&list)?; let m=load(dir)?; let segments=m["segments"].as_array().ok_or_else(||err("invalid manifest"))?; let journal_segment=if r.prefix.len()>segments.len() { journal::read(dir,segments.len(),segments.last().and_then(|s|s["end_ms"].as_u64()),None)?.map(|(_,segment)|segment) } else {None}; for (i,p) in r.prefix.iter().enumerate() { let absolute=fs::canonicalize(p)?; let s=absolute.to_str().ok_or_else(|| err("non-UTF8 path"))?.replace('\\',"/").replace('\'',"'\\''"); writeln!(f,"file '{s}'")?;
        // Segment boundaries follow the video clock. AAC packets can straddle
        // a boundary and must not lengthen each successive concat interval.
        let segment=segments.get(i).or(journal_segment.as_ref()).ok_or_else(||err("missing segment metadata"))?;
        if segment["video_clock"] != true {continue;}
        let duration=segment["end_ms"].as_u64().and_then(|end|end.checked_sub(segment["start_ms"].as_u64()?)).ok_or_else(||err("invalid duration"))?;
        writeln!(f,"duration {}.{:03}",duration/1000,duration%1000)?;
    } drop(f);
        check()?; let stderr=OpenOptions::new().write(true).create_new(true).open(&diagnostic)?; let mut child=Command::new("ffmpeg").args(["-v","error","-nostdin","-f","concat","-safe","0","-i"]).arg(&list).args(["-c:v","copy","-af","aresample=async=1:min_hard_comp=0.001:first_pts=0","-c:a","aac","-f","mp4","-n"]).arg(&temp).stderr(stderr).spawn()?;
        #[cfg(test)] if std::env::var_os("RECORDING_CANCEL_AFTER_SPAWN").is_some() { cancelled.store(true,std::sync::atomic::Ordering::Release); }
        let status=loop { if let Err(e)=check() { let _=child.kill(); let _=child.wait(); return Err(e); } match child.try_wait() { Ok(Some(status))=>break status, Ok(None)=>{}, Err(e)=>{ let _=child.kill(); let _=child.wait(); return Err(e); } } std::thread::sleep(std::time::Duration::from_millis(20)); };
        use std::io::Read; let mut details=Vec::new(); if let Ok(file)=fs::File::open(&diagnostic) { let _=file.take(16384).read_to_end(&mut details); } if !status.success() { return Err(err(format!("ffmpeg failed: {status}: {}",String::from_utf8_lossy(&details)))); } check()?; probe(&temp)?; OpenOptions::new().write(true).open(&temp)?.sync_all()?; if cfg!(test) && std::env::var_os("RECORDING_FAIL_EXPORT").is_some() { return Err(err("injected export failure")); } let proof = if r.cut.is_none() && r.prefix.len()==segments.len() {crate::verified_export::proof(dir,&temp).ok()} else {None};
        check()?;
        publish(&temp,destination)?;
        if let Some(record)=proof {
            if let Err(e)=crate::verified_export::save(dir,&record) {eprintln!("No se pudo vincular la exportación: {e}");}
        }
        Ok::<(),io::Error>(())
    })(); let _=fs::remove_file(&list); let _=fs::remove_file(&temp); let _=fs::remove_file(&diagnostic); result?; Ok(r)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timed_probe_rejects_drift_and_invalid_timestamps() {
        let mut tracks = [
            json!({"codec_type":"video","start_time":"0","duration":"2"}),
            json!({"codec_type":"audio","start_time":"0","duration":"2.02"}),
        ];
        verify_duration(&tracks, 2000).unwrap();
        assert!(verify_duration(&tracks, 1000).is_err());
        for start in ["0.2", "-0.1", "NaN", "N/A"] {
            tracks[1]["start_time"] = json!(start);
            assert!(verify_duration(&tracks, 2000).is_err());
        }
    }

    #[test]
    fn cached_profile_checks_compatibility_and_refreshes_on_resize() {
        let path = std::env::temp_dir().join(format!("profile-{}.mp4", std::process::id()));
        assert!(Command::new("ffmpeg").args(["-v","error","-f","lavfi","-i","testsrc=size=64x64:rate=15",
            "-f","lavfi","-i","sine=frequency=440","-t","1","-c:v","libx264","-pix_fmt","yuv420p","-c:a","aac","-y"])
            .arg(&path).status().unwrap().success());
        let mut reference = StreamReference::default();
        let profile = probe(&path).unwrap();
        assert!(reference.matches(&path, &profile).unwrap());
        assert!(!reference.matches(&path, &json!([])).unwrap());
        fs::write(&path, b"invalid").unwrap();
        assert!(reference.matches(&path, &profile).is_err());
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn salvage_preserves_partial_and_previous_destination() {
        let d=std::env::temp_dir().join(format!("salvage-test-{}",std::process::id())); let _=fs::remove_dir_all(&d); fs::create_dir_all(&d).unwrap(); let input=d.join("openscreen.partial.mp4"); let output=d.join("export.mp4");
        assert!(Command::new("ffmpeg").args(["-v","error","-f","lavfi","-i","testsrc=size=64x64:rate=15","-f","lavfi","-i","sine=frequency=440","-t","2","-c:v","libx264","-pix_fmt","yuv420p","-g","15","-c:a","aac","-movflags","frag_keyframe+empty_moov","-y"]).arg(&input).status().unwrap().success()); let before=fs::read(&input).unwrap(); salvage_fragmented_mp4(&input,&output).unwrap(); assert_eq!(fs::read(&input).unwrap(),before); probe(&output).unwrap(); assert!(salvage_fragmented_mp4(&input,&input).is_err()); let previous=fs::read(&output).unwrap(); let cancelled=std::sync::atomic::AtomicBool::new(true); assert_eq!(salvage_fragmented_mp4_cancelable(&input,&output,&cancelled).unwrap_err().kind(),io::ErrorKind::Interrupted); assert_eq!(fs::read(&input).unwrap(),before); assert_eq!(fs::read(&output).unwrap(),previous); fs::write(&input,b"invalid").unwrap(); assert!(salvage_fragmented_mp4(&input,&output).is_err()); assert_eq!(fs::read(&output).unwrap(),previous); fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn salvage_external_fixture_when_supplied() {
        let Some(source)=std::env::var_os("SALVAGE_FIXTURE") else { return; };
        let d=std::env::temp_dir().join(format!("salvage-external-{}",std::process::id())); fs::create_dir_all(&d).unwrap(); let input=d.join("openscreen.partial.mp4"); let output=d.join("export.mp4"); fs::copy(source,&input).unwrap(); let before=fs::read(&input).unwrap(); salvage_fragmented_mp4(&input,&output).unwrap(); assert_eq!(fs::read(&input).unwrap(),before); assert!(Command::new("ffmpeg").args(["-v","error","-xerror","-i"]).arg(&output).args(["-f","null","-"]).status().unwrap().success()); fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn cancelled_export_preserves_destination_and_source() {
        let d=std::env::temp_dir().join(format!("recording-cancel-{}",std::process::id())); let _=fs::remove_dir_all(&d); fs::create_dir_all(&d).unwrap(); let p=d.join("input.mp4");
        assert!(Command::new("ffmpeg").args(["-v","error","-f","lavfi","-i","testsrc=size=64x64:rate=15","-f","lavfi","-i","sine=frequency=440","-t","1","-c:v","libx264","-pix_fmt","yuv420p","-c:a","aac","-y"]).arg(&p).status().unwrap().success()); commit(&d,&p,0,1000).unwrap();
        let dest=d.with_extension("mp4"); fs::write(&dest,b"previous destination").unwrap(); let cancelled=std::sync::atomic::AtomicBool::new(true);
        assert_eq!(export_cancelable(&d,&dest,&cancelled).err().unwrap().kind(),io::ErrorKind::Interrupted); assert_eq!(fs::read(&dest).unwrap(),b"previous destination"); assert_eq!(recover(&d).unwrap().prefix.len(),1); fs::remove_file(dest).unwrap(); fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn cancel_running_ffmpeg_preserves_destination() {
        if let Ok(path)=std::env::var("RECORDING_CANCEL_DIR") { let d=PathBuf::from(path); let flag=std::sync::atomic::AtomicBool::new(false); assert_eq!(export_cancelable(&d,&d.with_extension("mp4"),&flag).err().unwrap().kind(),io::ErrorKind::Interrupted); return; }
        let d=std::env::temp_dir().join(format!("recording-cancel-running-{}",std::process::id())); let _=fs::remove_dir_all(&d); fs::create_dir_all(&d).unwrap(); let p=d.join("input.mp4");
        assert!(Command::new("ffmpeg").args(["-v","error","-f","lavfi","-i","testsrc=size=64x64:rate=15","-f","lavfi","-i","sine=frequency=440","-t","1","-c:v","libx264","-pix_fmt","yuv420p","-c:a","aac","-y"]).arg(&p).status().unwrap().success()); commit(&d,&p,0,1000).unwrap(); let dest=d.with_extension("mp4"); fs::write(&dest,b"previous destination").unwrap();
        assert!(Command::new(std::env::current_exe().unwrap()).args(["--exact","recording::tests::cancel_running_ffmpeg_preserves_destination"]).env("RECORDING_CANCEL_DIR",&d).env("RECORDING_CANCEL_AFTER_SPAWN","1").status().unwrap().success()); assert_eq!(fs::read(&dest).unwrap(),b"previous destination"); assert_eq!(recover(&d).unwrap().prefix.len(),1); fs::remove_file(dest).unwrap(); fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn forced_exit_preserves_commit() { let d=std::env::temp_dir().join(format!("recording-kill-{}",std::process::id())); if let Ok(path)=std::env::var("RECORDING_KILL_DIR") { let dir=PathBuf::from(path); let p=dir.join("input.mp4"); assert!(Command::new("ffmpeg").args(["-v","error","-f","lavfi","-i","testsrc=size=64x64:rate=15","-f","lavfi","-i","sine=frequency=440","-t","1","-c:v","libx264","-pix_fmt","yuv420p","-c:a","aac","-y"]).arg(&p).status().unwrap().success()); commit(&dir,&p,0,1000).unwrap(); fs::write(dir.join("ready"),b"ready").unwrap(); std::thread::sleep(std::time::Duration::from_secs(60)); return; } fs::create_dir_all(&d).unwrap(); let mut child=Command::new(std::env::current_exe().unwrap()).args(["--exact","recording::tests::forced_exit_preserves_commit"]).env("RECORDING_KILL_DIR",&d).spawn().unwrap(); for _ in 0..200 { if d.join("ready").exists() { break; } std::thread::sleep(std::time::Duration::from_millis(100)); } assert!(d.join("ready").exists()); child.kill().unwrap(); child.wait().unwrap(); assert_eq!(recover(&d).unwrap().prefix.len(),1); fs::remove_dir_all(d).unwrap(); }
    #[test]
    fn export_failure_preserves_destination() {
        if let Ok(path)=std::env::var("RECORDING_EXPORT_DIR") { let d=PathBuf::from(path); assert!(export(&d,&d.with_extension("mp4")).is_err()); return; }
        let d=std::env::temp_dir().join(format!("recording-export-failure-{}",std::process::id())); let _=fs::remove_dir_all(&d); fs::create_dir_all(&d).unwrap(); let p=d.join("input.mp4");
        assert!(Command::new("ffmpeg").args(["-v","error","-f","lavfi","-i","testsrc=size=64x64:rate=15","-f","lavfi","-i","sine=frequency=440","-t","1","-c:v","libx264","-pix_fmt","yuv420p","-c:a","aac","-y"]).arg(&p).status().unwrap().success()); commit(&d,&p,0,1000).unwrap(); let dest=d.with_extension("mp4"); fs::write(&dest,b"previous destination").unwrap();
        assert!(Command::new(std::env::current_exe().unwrap()).args(["--exact","recording::tests::export_failure_preserves_destination"]).env("RECORDING_EXPORT_DIR",&d).env("RECORDING_FAIL_EXPORT","1").status().unwrap().success()); assert_eq!(fs::read(&dest).unwrap(),b"previous destination"); fs::remove_file(dest).unwrap(); fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn discontinuities_survive_commits() {
        let d=std::env::temp_dir().join(format!("recording-discontinuity-{}",std::process::id())); let _=fs::remove_dir_all(&d); fs::create_dir_all(&d).unwrap();
        record_discontinuities(&d,&[(123,7)]).unwrap(); let p=d.join("input.mp4"); assert!(Command::new("ffmpeg").args(["-v","error","-f","lavfi","-i","testsrc=size=64x64:rate=15","-f","lavfi","-i","sine=frequency=440","-t","1","-c:v","libx264","-pix_fmt","yuv420p","-c:a","aac","-y"]).arg(&p).status().unwrap().success()); commit(&d,&p,0,1000).unwrap(); record_discontinuities(&d,&[(456,8),(789,9)]).unwrap(); let m=load(&d).unwrap(); assert_eq!(m["segments"].as_array().unwrap().len(),1); assert_eq!(m["discontinuities"],json!([{"timestamp_100ns":123,"device_index":7},{"timestamp_100ns":456,"device_index":8},{"timestamp_100ns":789,"device_index":9}])); assert_eq!(recover(&d).unwrap().prefix.len(),1); fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn disk_full_commit_preserves_confirmed_prefix() {
        if let Ok(path)=std::env::var("RECORDING_FULL_DIR") { let d=PathBuf::from(path); let error=commit(&d,&d.join("input2.mp4"),1000,2000).unwrap_err(); assert_eq!(error.kind(),io::ErrorKind::StorageFull); return; }
        let d=std::env::temp_dir().join(format!("recording-full-{}",std::process::id())); let _=fs::remove_dir_all(&d); fs::create_dir_all(&d).unwrap();
        let input=d.join("input.mp4"); assert!(Command::new("ffmpeg").args(["-v","error","-f","lavfi","-i","testsrc=size=64x64:rate=15","-f","lavfi","-i","sine=frequency=440","-t","1","-c:v","libx264","-pix_fmt","yuv420p","-c:a","aac","-y"]).arg(&input).status().unwrap().success()); fs::copy(&input,d.join("input2.mp4")).unwrap(); commit(&d,&input,0,1000).unwrap(); let before=fs::read(d.join("manifest.json")).unwrap();
        assert!(Command::new(std::env::current_exe().unwrap()).args(["--exact","recording::tests::disk_full_commit_preserves_confirmed_prefix"]).env("RECORDING_FULL_DIR",&d).env("RECORDING_FAIL_MANIFEST_WRITE","1").status().unwrap().success()); assert_eq!(fs::read(d.join("manifest.json")).unwrap(),before); let r=recover(&d).unwrap(); assert_eq!(r.prefix.len(),1); assert_eq!(r.orphans.len(),1); fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn interruption_checkpoints() {
        if let Ok(path)=std::env::var("RECORDING_CHECKPOINT_DIR") { let dir=PathBuf::from(path); let p=dir.join("input.mp4"); commit(&dir,&p,0,1000).unwrap(); panic!("checkpoint did not stop process"); }
        for stage in ["segment","manifest_temp","manifest_published"] {
            let d=std::env::temp_dir().join(format!("recording-checkpoint-{}-{stage}",std::process::id())); let _=fs::remove_dir_all(&d); fs::create_dir_all(&d).unwrap();
            let p=d.join("input.mp4"); assert!(Command::new("ffmpeg").args(["-v","error","-f","lavfi","-i","testsrc=size=64x64:rate=15","-f","lavfi","-i","sine=frequency=440","-t","1","-c:v","libx264","-pix_fmt","yuv420p","-c:a","aac","-y"]).arg(&p).status().unwrap().success());
            let status=Command::new(std::env::current_exe().unwrap()).args(["--exact","recording::tests::interruption_checkpoints"]).env("RECORDING_CHECKPOINT_DIR",&d).env("RECORDING_CHECKPOINT",stage).status().unwrap(); assert!(!status.success()); let recovery=recover(&d).unwrap();
            if stage=="manifest_published" { assert_eq!(recovery.prefix.len(),1); } else { assert_eq!(recovery.prefix.len(),0); assert_eq!(recovery.orphans.len(),1); } if stage=="manifest_temp" { assert_eq!(recovery.incomplete.len(),1); } fs::remove_dir_all(d).unwrap();
        }
    }
    #[test]
    fn commit_recover_export_and_corruption() {
        let d=std::env::temp_dir().join(format!("recording-test-{}",std::process::id())); let _=fs::remove_dir_all(&d); fs::create_dir_all(&d).unwrap();
        for i in 0..3 { let p=d.join(format!("input-{i}.tmp.mp4")); let status=Command::new("ffmpeg").args(["-v","error","-f","lavfi","-i","testsrc=size=64x64:rate=15","-f","lavfi","-i","sine=frequency=440:sample_rate=48000","-t","1","-c:v","libx264","-pix_fmt","yuv420p","-c:a","aac","-y"]).arg(&p).status().unwrap(); assert!(status.success()); assert_eq!(commit(&d,&p,i*1000,(i+1)*1000).unwrap(),i); }
        assert_eq!(recover(&d).unwrap().prefix.len(),3); let invalid=d.join("bad.mp4"); assert!(Command::new("ffmpeg").args(["-v","error","-f","lavfi","-i","testsrc=size=32x32:rate=15","-f","lavfi","-i","sine=frequency=440:sample_rate=48000","-t","1","-c:v","libx264","-pix_fmt","yuv420p","-c:a","aac","-y"]).arg(&invalid).status().unwrap().success()); assert!(commit(&d,&invalid,3000,4000).is_err()); fs::remove_file(invalid).unwrap(); assert!(export(&d,&d.join("manifest.json")).is_err()); assert!(export(&d,&d.join("segment-00000000.mp4")).is_err()); assert!(export(&d,&d.join(".").join("segment-00000000.mp4")).is_err()); let out=d.with_extension("export.mp4"); fs::write(&out,b"existing destination").unwrap(); let saved=fs::read(d.join("manifest.json")).unwrap(); fs::write(d.join("manifest.json"),b"invalid").unwrap(); assert!(export(&d,&out).is_err()); assert_eq!(fs::read(&out).unwrap(),b"existing destination"); fs::write(d.join("manifest.json"),&saved).unwrap(); export(&d,&out).unwrap(); probe(&out).unwrap(); fs::remove_file(out).unwrap();
        let mut gap_manifest: Value=serde_json::from_slice(&saved).unwrap(); gap_manifest["segments"][1]["start_ms"]=json!(1100); fs::write(d.join("manifest.json"),serde_json::to_vec(&gap_manifest).unwrap()).unwrap(); let gap=recover(&d).unwrap(); assert_eq!(gap.prefix.len(),1); assert_eq!(gap.gaps,vec![(1000,1100)]); assert_eq!(gap.cut.as_deref(),Some("gap before segment 1")); let gap_out=d.with_extension("gap.mp4"); let exported=export(&d,&gap_out).unwrap(); assert_eq!(exported.prefix.len(),1); assert_eq!(exported.gaps,vec![(1000,1100)]); probe(&gap_out).unwrap(); fs::remove_file(gap_out).unwrap(); fs::write(d.join("manifest.json"),&saved).unwrap();
        let resized=d.join("resized.mp4"); assert!(Command::new("ffmpeg").args(["-v","error","-f","lavfi","-i","testsrc=size=96x64:rate=15","-f","lavfi","-i","sine=frequency=440:sample_rate=48000","-t","1","-c:v","libx264","-pix_fmt","yuv420p","-c:a","aac","-y"]).arg(&resized).status().unwrap().success()); let second=d.join("segment-00000001.mp4"); let original=fs::read(&second).unwrap(); fs::copy(&resized,&second).unwrap(); let mut resized_manifest: Value=serde_json::from_slice(&saved).unwrap(); resized_manifest["segments"][1]["size"]=json!(fs::metadata(&second).unwrap().len()); fs::write(d.join("manifest.json"),serde_json::to_vec(&resized_manifest).unwrap()).unwrap(); let recovery=recover(&d).unwrap(); assert_eq!(recovery.prefix.len(),1); assert_eq!(recovery.cut.as_deref(),Some("incompatible segment 1")); let resized_out=d.with_extension("resized.mp4"); let exported=export(&d,&resized_out).unwrap(); assert_eq!(exported.prefix.len(),1); assert_eq!(exported.cut.as_deref(),Some("incompatible segment 1")); probe(&resized_out).unwrap(); fs::remove_file(resized_out).unwrap(); fs::write(&second,original).unwrap(); fs::write(d.join("manifest.json"),&saved).unwrap(); fs::remove_file(resized).unwrap();
        fs::write(d.join("segment-00000001.mp4"),b"broken").unwrap(); let r=recover(&d).unwrap(); assert_eq!(r.prefix.len(),1); assert!(r.cut.is_some()); let partial=d.with_extension("partial.mp4"); let exported=export(&d,&partial).unwrap(); assert_eq!(exported.prefix.len(),1); assert!(exported.cut.is_some()); probe(&partial).unwrap(); assert!(Command::new("ffmpeg").args(["-v","error","-xerror","-i"]).arg(&partial).args(["-f","null","-"]).status().unwrap().success()); fs::remove_file(partial).unwrap();
        fs::write(d.join("segment-99999999.mp4"),b"orphan").unwrap(); fs::write(d.join("pending.tmp"),b"partial").unwrap(); let r=recover(&d).unwrap(); assert_eq!(r.prefix.len(),1); assert_eq!(r.cut.as_deref(),Some("invalid segment 1")); assert_eq!(r.orphans,vec![d.join("segment-99999999.mp4")]); assert_eq!(r.incomplete,vec![d.join("pending.tmp")]); assert!(d.join("segment-00000002.mp4").exists());
        fs::remove_dir_all(d).unwrap();
    }
}















/// Synthetic media duration, not a wall-clock capture or hardware benchmark.
#[cfg(test)]
#[test]
#[ignore = "long synthetic media export, requires ffmpeg and ffprobe"]
fn ten_minute_static_motion_export() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("recording");
    let temp = root.path().join("input.mp4");
    for (n, source) in ["color=c=blue:s=160x90:r=15", "testsrc2=size=160x90:rate=15"].iter().enumerate() {
        assert!(Command::new("ffmpeg").args(["-v","error","-f","lavfi","-i",source,
            "-f","lavfi","-i","sine=frequency=440:sample_rate=48000","-t","300",
            "-c:v","libx264","-preset","ultrafast","-pix_fmt","yuv420p","-c:a","aac"])
            .arg(&temp).status().unwrap().success());
        let start = n as u64 * 300_000;
        commit(&dir,&temp,start,start+300_000).unwrap();
        assert_eq!(recover(&dir).unwrap().prefix.len(), n+1);
    }
    let dest = root.path().join("final.mp4");
    export(&dir,&dest).unwrap();
    probe(&dest).unwrap();
    let result = Command::new("ffprobe").args(["-v","error","-show_entries","format=duration","-of","csv=p=0"]).arg(&dest).output().unwrap();
    let seconds = String::from_utf8(result.stdout).unwrap().trim().parse::<f64>().unwrap();
    println!("Duración exportada: {seconds} s");
    assert!((seconds-600.0).abs() < 0.15);
    assert!(Command::new("ffmpeg").args(["-v","error","-xerror","-i"]).arg(&dest).args(["-f","null","-"]).status().unwrap().success());
}

#[cfg(test)] mod resume_position_tests {
    #[test] fn rejects_empty_and_invalid_manifest() {
        let dir=tempfile::tempdir().unwrap();
        assert!(super::resume_position(dir.path()).is_err());
        std::fs::write(dir.path().join("manifest.json"),b"{}" ).unwrap();
        assert!(super::resume_position(dir.path()).is_err());
    }
}

