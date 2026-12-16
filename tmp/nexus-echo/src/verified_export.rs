//! Bind a local export to its source manifest. This detects replacements;
//! it is not a signature or protection against a writer controlling both files.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read},
    path::Path,
};
fn hash(path: &Path) -> io::Result<String> {
    let mut input = fs::File::open(path)?;
    let mut digest = Sha256::new();
    let mut buf = [0; 65536];
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        digest.update(&buf[..n]);
    }
    Ok(digest
        .finalize()
        .iter()
        .map(|n| format!("{n:02x}"))
        .collect())
}
pub fn proof(dir: &Path, mp4: &Path) -> io::Result<Value> {
    Ok(
        json!({"schema":1,"manifest_sha256":hash(&dir.join("manifest.json"))?,"mp4_sha256":hash(mp4)?}),
    )
}
#[allow(dead_code)]
pub fn save(dir: &Path, record: &Value) -> io::Result<()> {
    let mut f = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut f, record)?;
    f.as_file().sync_all()?;
    f.persist(dir.join("export-proof.json"))
        .map_err(|e| e.error)?;
    Ok(())
}
#[allow(dead_code)]
pub fn verify(dir: &Path, mp4: &Path) -> bool {
    let Ok(bytes) = fs::read(dir.join("export-proof.json")) else {
        return false;
    };
    let Ok(record) = serde_json::from_slice::<Value>(&bytes) else {
        return false;
    };
    proof(dir, mp4).is_ok_and(|actual| actual == record)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detects_replaced_media_and_changed_manifest() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let mp4 = dir.join("test.mp4");
        let manifest = dir.join("manifest.json");
        fs::write(&manifest, b"first").unwrap();
        fs::write(&mp4, b"AAAA").unwrap();
        assert!(!verify(dir, &mp4));
        save(dir, &proof(dir, &mp4).unwrap()).unwrap();
        assert!(verify(dir, &mp4));
        fs::write(&mp4, b"BBBB").unwrap();
        assert!(!verify(dir, &mp4));
        fs::write(&mp4, b"AAAA").unwrap();
        fs::write(manifest, b"later").unwrap();
        assert!(!verify(dir, &mp4));
    }
}
