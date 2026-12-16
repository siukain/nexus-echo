use anyhow::{Context, Result, bail, ensure};
use ort::{session::Session, value::Tensor};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{Read, Write},
    ops::Range,
    path::PathBuf,
    time::Duration,
};
use tempfile::NamedTempFile;

use crate::config::{model_cache, offline};

const MODEL_URL: &str = "https://raw.githubusercontent.com/SYSTRAN/faster-whisper/v1.2.1/faster_whisper/assets/silero_vad_v6.onnx";
const MODEL_SHA256: &str = "4cbf549b8326f60f80f2536d9eefeb450a9abe83365a098031c89719f1be17d2";
const WINDOW: usize = 512;
const CONTEXT: usize = 64;
const SILENCE: usize = 32_000;
const SPEECH_PAD: usize = 6_400;
const SAMPLE_RATE: f64 = 16_000.0;

pub struct Silero {
    session: Session,
}

impl Silero {
    pub fn load() -> Result<Self> {
        #[cfg(windows)]
        crate::windows_ort::init()?;
        let path = model_path()?;
        let session = Session::builder()?
            .with_intra_threads(1)?
            .with_inter_threads(1)?
            .commit_from_file(path)?;
        Ok(Self { session })
    }

    pub fn speech(&mut self, samples: &[f32]) -> Result<Speech> {
        let frames = samples.len() / WINDOW + 1;
        let mut signal = vec![0.0; frames * (WINDOW + CONTEXT)];
        for frame in 0..frames {
            let start = frame * WINDOW;
            let end = (start + WINDOW).min(samples.len());
            let context_start = start.saturating_sub(CONTEXT);
            let initial_padding = CONTEXT - (start - context_start);
            let output_start = frame * (WINDOW + CONTEXT);
            signal[output_start + initial_padding..output_start + CONTEXT + end - start]
                .copy_from_slice(&samples[context_start..end]);
        }
        let input = Tensor::from_array(([frames, WINDOW + CONTEXT], signal.into_boxed_slice()))?;
        let h = Tensor::from_array(([1, 1, 128], vec![0.0_f32; 128].into_boxed_slice()))?;
        let c = Tensor::from_array(([1, 1, 128], vec![0.0_f32; 128].into_boxed_slice()))?;
        let output = self
            .session
            .run(ort::inputs! {"input" => input, "h" => h, "c" => c})?;
        let (_, probabilities) = output[0].try_extract_tensor::<f32>()?;
        ensure!(probabilities.len() == frames, "Salida de Silero inesperada");
        let intervals = speech_intervals(probabilities, samples.len());
        let mut audio = Vec::new();
        let mut timeline = Vec::with_capacity(intervals.len());
        for interval in intervals {
            let removed = interval.start - audio.len();
            audio.extend_from_slice(&samples[interval]);
            timeline.push((audio.len(), removed));
        }
        Ok(Speech { audio, timeline })
    }
}

pub struct Speech {
    pub audio: Vec<f32>,
    timeline: Vec<(usize, usize)>,
}

impl Speech {
    pub fn original_time(&self, seconds: f64, is_end: bool) -> f64 {
        let sample = (seconds * SAMPLE_RATE) as usize;
        let marks = self
            .timeline
            .partition_point(|&(end, _)| end < sample || (!is_end && end == sample));
        let offset = self
            .timeline
            .get(marks)
            .or_else(|| self.timeline.last())
            .map_or(0, |&(_, offset)| offset);
        ((seconds + offset as f64 / SAMPLE_RATE) * 100.0).round_ties_even() / 100.0
    }
}

fn speech_intervals(probabilities: &[f32], length: usize) -> Vec<Range<usize>> {
    let mut intervals = Vec::new();
    let mut start = None;
    let mut possible_end = None;
    for (index, &probability) in probabilities.iter().enumerate() {
        let position = index * WINDOW;
        if probability >= 0.5 {
            possible_end = None;
            start.get_or_insert(position);
        } else if probability < 0.35
            && let Some(begin) = start
        {
            let end = *possible_end.get_or_insert(position);
            if position - end >= SILENCE {
                if end > begin {
                    intervals.push(begin..end);
                }
                start = None;
                possible_end = None;
            }
        }
    }
    if let Some(begin) = start
        && begin < length
    {
        intervals.push(begin..length);
    }
    if let Some(first) = intervals.first_mut() {
        first.start = first.start.saturating_sub(SPEECH_PAD);
    }
    for index in 1..intervals.len() {
        let gap = intervals[index].start - intervals[index - 1].end;
        let padding = SPEECH_PAD.min(gap / 2);
        intervals[index - 1].end += padding;
        intervals[index].start -= padding;
    }
    if let Some(last) = intervals.last_mut() {
        last.end = (last.end + SPEECH_PAD).min(length);
    }
    intervals
}

fn model_path() -> Result<PathBuf> {
    if let Some(path) = env::var_os("WHISPER_VAD_MODEL") {
        return Ok(PathBuf::from(path));
    }
    let directory = model_cache()
        .context("No se encontró la carpeta de modelos locales")?
        .join("nexus-echo");
    let path = directory.join("silero-vad-v6-1.2.1.onnx");
    if let Ok(bytes) = fs::read(&path)
        && checksum_matches(&bytes)
    {
        return Ok(path);
    }
    if offline() {
        bail!("Modelo Silero ausente de la caché: {}", path.display());
    }
    fs::create_dir_all(&directory)?;
    let response = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(60))
        .build()
        .get(MODEL_URL)
        .call()?;
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(8 * 1024 * 1024)
        .read_to_end(&mut bytes)?;
    ensure!(
        checksum_matches(&bytes),
        "La descarga de Silero no coincide con la versión esperada"
    );
    let mut staged = NamedTempFile::new_in(directory)?;
    staged.write_all(&bytes)?;
    staged.persist(&path)?;
    Ok(path)
}

fn checksum_matches(bytes: &[u8]) -> bool {
    format!("{:x}", Sha256::digest(bytes)) == MODEL_SHA256
}
