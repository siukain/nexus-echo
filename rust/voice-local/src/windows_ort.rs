use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{self, Read},
    path::PathBuf,
    time::Duration,
};
use tempfile::NamedTempFile;
use zip::ZipArchive;

use crate::config::{model_cache, offline};

const VERSION: &str = "1.22.0";
const LIBRARY: &str = "onnxruntime.dll";
const PROVIDERS: &str = "onnxruntime_providers_shared.dll";

pub fn init() -> Result<()> {
    let path =
        env::var_os("ORT_DYLIB_PATH").map_or_else(runtime_path, |path| Ok(PathBuf::from(path)))?;
    ort::init_from(path.to_str().context("Ruta ONNX Runtime inválida")?).commit()?;
    Ok(())
}

fn runtime_path() -> Result<PathBuf> {
    let (architecture, archive_hash, library_hash, providers_hash) = match env::consts::ARCH {
        "x86_64" => (
            "x64",
            "174C616EFC0271194488642A72F1A514E01487DA4DFE84C49296D66E40EBE0DA",
            "579B636403983254346A5C1D80BD28F1519CD1E284CD204F8D4FF41F8D711559",
            "BA00EA1EF846C9B909C7854BC56C51051A20F9773B3E1153DDA118D4B85D0B93",
        ),
        "aarch64" => (
            "arm64",
            "7008F7FF82F8E7DE563A22F2B590E08E706A1289EBA606B93DE2B56EDFB1E04B",
            "79281671A386ED1BAAB9DBDBB09FE55F99577011472E9526CF9D0B468BB6BCC7",
            "E80BF226D099FC040F4F18B5D65AA1AE33BCB3F5821F9570B866C4A64E410C83",
        ),
        architecture => bail!("ONNX Runtime no está disponible para {architecture}"),
    };
    let bundle = format!("onnxruntime-win-{architecture}-{VERSION}");
    let directory = model_cache()
        .context("No se encontró la carpeta de modelos locales")?
        .join("nexus-echo")
        .join(&bundle);
    let library = directory.join(LIBRARY);
    let providers = directory.join(PROVIDERS);
    if fs::File::open(&library).is_ok_and(|file| hash_matches(file, library_hash))
        && fs::File::open(&providers).is_ok_and(|file| hash_matches(file, providers_hash))
    {
        return Ok(library);
    }
    if offline() {
        bail!("ONNX Runtime ausente de la caché: {}", directory.display());
    }
    fs::create_dir_all(&directory)?;
    let url = format!(
        "https://github.com/microsoft/onnxruntime/releases/download/v{VERSION}/{bundle}.zip"
    );
    let asset = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(300))
        .build()
        .get(&url)
        .call()?;
    let mut staged = NamedTempFile::new_in(&directory)?;
    io::copy(
        &mut asset.into_reader().take(128 * 1024 * 1024),
        &mut staged,
    )?;
    ensure!(
        hash_matches(staged.reopen()?, archive_hash),
        "La descarga de ONNX Runtime no coincide con la versión esperada"
    );
    let mut archive = ZipArchive::new(staged.reopen()?)?;
    for (name, target, hash) in [
        (PROVIDERS, &providers, providers_hash),
        (LIBRARY, &library, library_hash),
    ] {
        let mut source = archive.by_name(&format!("{bundle}/lib/{name}"))?;
        let mut temporary = NamedTempFile::new_in(&directory)?;
        io::copy(&mut source, &mut temporary)?;
        ensure!(
            hash_matches(temporary.reopen()?, hash),
            "La biblioteca de ONNX Runtime no coincide con la versión esperada"
        );
        if let Err(error) = temporary.persist(target) {
            ensure!(
                fs::File::open(target).is_ok_and(|file| hash_matches(file, hash)),
                error
            );
        }
    }
    Ok(library)
}

fn hash_matches(mut data: impl Read, expected: &str) -> bool {
    let mut digest = Sha256::new();
    io::copy(&mut data, &mut digest).is_ok() && format!("{:X}", digest.finalize()) == expected
}
