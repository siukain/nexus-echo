#[cfg(feature = "workspace")]
use wasm_bindgen::prelude::*;

const WORKLET_BATCH: usize = 2048;

#[cfg_attr(feature = "workspace", wasm_bindgen)]
#[derive(Default)]
pub struct PcmAccumulator {
    samples: Vec<f32>,
}

#[cfg_attr(feature = "workspace", wasm_bindgen)]
impl PcmAccumulator {
    #[cfg(any(test, feature = "workspace"))]
    #[cfg_attr(feature = "workspace", wasm_bindgen(constructor))]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn process(&mut self, input: &[f32]) -> Vec<f32> {
        self.samples.extend_from_slice(input);
        if self.samples.len() >= WORKLET_BATCH {
            return self.flush();
        }
        Vec::new()
    }

    pub fn flush(&mut self) -> Vec<f32> {
        std::mem::replace(&mut self.samples, Vec::with_capacity(WORKLET_BATCH))
    }
}

#[cfg(any(test, feature = "workspace"))]
#[cfg_attr(feature = "workspace", wasm_bindgen)]
pub fn wav(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&data_len.wrapping_add(36).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&sample_rate.wrapping_mul(2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for &sample in samples {
        let value = f64::from(sample.clamp(-1.0, 1.0));
        let scale = if value < 0.0 { 32768.0 } else { 32767.0 };
        out.extend_from_slice(&((value * scale) as i16).to_le_bytes());
    }
    out
}

#[cfg(feature = "workspace")]
#[wasm_bindgen]
pub fn audible(samples: &[f32]) -> bool {
    let energy = samples
        .iter()
        .map(|&sample| f64::from(sample).powi(2))
        .sum::<f64>();
    !samples.is_empty()
        && (energy / samples.len() as f64).sqrt().partial_cmp(&0.0001)
            != Some(std::cmp::Ordering::Less)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clips_and_quantizes_wav_as_browser_data_view_does() {
        let bytes = wav(&[-2.0, -0.5, -0.0, 0.5, 2.0, f32::NAN], 16000);
        assert_eq!(
            bytes,
            [
                82, 73, 70, 70, 48, 0, 0, 0, 87, 65, 86, 69, 102, 109, 116, 32, 16, 0, 0, 0, 1, 0,
                1, 0, 128, 62, 0, 0, 0, 125, 0, 0, 2, 0, 16, 0, 100, 97, 116, 97, 12, 0, 0, 0, 0,
                128, 0, 192, 0, 0, 255, 63, 255, 127, 0, 0
            ]
        );
    }

    #[test]
    fn keeps_whole_input_and_flushes_a_final_short_block() {
        let mut accumulator = PcmAccumulator::new();
        assert!(accumulator.process(&[0.1; 2047]).is_empty());
        let batch = accumulator.process(&[0.2, 0.3]);
        assert_eq!(batch.len(), 2049);
        assert_eq!(&batch[2047..], &[0.2, 0.3]);
        assert!(accumulator.process(&[0.4]).is_empty());
        assert_eq!(accumulator.flush(), [0.4]);
        assert!(accumulator.flush().is_empty());
    }
}
