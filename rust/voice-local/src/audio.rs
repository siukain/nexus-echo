use anyhow::{Result, ensure};
use hound::{SampleFormat, WavReader, WavSpec, WavWriter};
use std::io::{Cursor, ErrorKind};
use symphonia::{
    core::{
        audio::SampleBuffer, codecs::DecoderOptions, errors::Error as DecodeError,
        formats::FormatOptions, io::MediaSourceStream, meta::MetadataOptions, probe::Hint,
    },
    default::{get_codecs, get_probe},
};

const SAMPLE_RATE: usize = 16_000;

pub fn decode_audio(bytes: Vec<u8>) -> Result<Vec<f32>> {
    if bytes.starts_with(b"RIFF")
        && let Ok(samples) = decode_wave(&bytes)
    {
        return Ok(samples);
    }
    decode_media(bytes)
}

fn decode_wave(bytes: &[u8]) -> Result<Vec<f32>> {
    let mut reader = WavReader::new(Cursor::new(bytes))?;
    let spec = reader.spec();
    let channels = usize::from(spec.channels);
    let rate = spec.sample_rate as usize;
    let frames = reader.duration() as usize;
    ensure!(
        channels > 0 && (8_000..=192_000).contains(&rate) && frames > 0 && frames <= rate * 15,
        "Audio vacío o duración/formato no válido (máximo 15 s)"
    );
    let samples = match spec.sample_format {
        SampleFormat::Float => reader.samples::<f32>().collect::<hound::Result<Vec<_>>>()?,
        SampleFormat::Int => {
            let scale = (1_u64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|sample| sample.map(|value| value as f32 / scale))
                .collect::<hound::Result<Vec<_>>>()?
        }
    };
    let mono: Vec<f32> = samples
        .chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect();
    Ok(resample(mono, rate))
}

fn decode_media(bytes: Vec<u8>) -> Result<Vec<f32>> {
    let stream = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let format_options = FormatOptions {
        enable_gapless: true,
        ..Default::default()
    };
    let mut format = get_probe()
        .format(
            &Hint::new(),
            stream,
            &format_options,
            &MetadataOptions::default(),
        )?
        .format;
    let track = format
        .default_track()
        .ok_or_else(|| anyhow::anyhow!("Audio sin una pista compatible"))?;
    let track_id = track.id;
    let mut decoder = get_codecs().make(&track.codec_params, &DecoderOptions::default())?;
    let mut input_rate = None;
    let mut mono = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(DecodeError::IoError(error)) if error.kind() == ErrorKind::UnexpectedEof => break,
            Err(error) => return Err(error.into()),
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = decoder.decode(&packet)?;
        let spec = *decoded.spec();
        let rate = spec.rate as usize;
        let channels = spec.channels.count();
        ensure!(
            channels > 0
                && (8_000..=192_000).contains(&rate)
                && input_rate.is_none_or(|n| n == rate),
            "Audio vacío o duración/formato no válido (máximo 15 s)"
        );
        ensure!(
            mono.len() + decoded.frames() <= rate * 15,
            "Audio vacío o duración/formato no válido (máximo 15 s)"
        );
        input_rate = Some(rate);
        let mut samples = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        samples.copy_interleaved_ref(decoded);
        mono.extend(
            samples
                .samples()
                .chunks_exact(channels)
                .map(|frame| frame.iter().sum::<f32>() / channels as f32),
        );
    }
    ensure!(
        !mono.is_empty(),
        "Audio vacío o duración/formato no válido (máximo 15 s)"
    );
    let rate = input_rate.ok_or_else(|| anyhow::anyhow!("Audio sin una frecuencia de muestreo"))?;
    Ok(resample(mono, rate))
}

fn resample(mono: Vec<f32>, rate: usize) -> Vec<f32> {
    if rate == SAMPLE_RATE {
        return mono;
    }
    let length = ((mono.len() * SAMPLE_RATE) as f64 / rate as f64).round_ties_even() as usize;
    (0..length)
        .map(|n| {
            let position = (n * rate) as f64 / SAMPLE_RATE as f64;
            let index = position as usize;
            let first = mono[index];
            let second = mono.get(index + 1).copied().unwrap_or(first);
            first + (second - first) * position.fract() as f32
        })
        .collect()
}

pub fn encode_wave(samples: &[f32], rate: u32) -> Result<Vec<u8>> {
    let mut output = Cursor::new(Vec::new());
    let spec = WavSpec {
        channels: 1,
        sample_rate: rate,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut writer = WavWriter::new(&mut output, spec)?;
    for sample in samples {
        writer.write_sample((sample * 32768.0).floor().clamp(-32768.0, 32767.0) as i16)?;
    }
    writer.finalize()?;
    Ok(output.into_inner())
}
