// Standalone, temporary hook probe. No approval decision is returned.
// Pass the absolute output path as the first argument, or set CODEX_HOOK_PROBE_FILE.
use std::fs::OpenOptions;
use std::io::{self, Read, Write};

fn main() {
    // Never let a failed probe interrupt a Codex turn or decide a permission.
    let _ = record();
    println!("{{}}");
}

fn record() -> io::Result<()> {
    let path = std::env::args_os().nth(1).or_else(|| std::env::var_os("CODEX_HOOK_PROBE_FILE"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "probe output not configured"))?;
    if !std::path::Path::new(&path).is_absolute() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "absolute output path required"));
    }
    let mut input = String::new();
    io::stdin().take(1_048_576).read_to_string(&mut input)?;
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    // Preserve JSON as a single JSONL record, even when the input is formatted.
    let compact = input.lines().collect::<Vec<_>>().join(" ");
    writeln!(file, "{compact}")
}
