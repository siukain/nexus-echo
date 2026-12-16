//! Controlled, video-only WGC smoke test. Not the production recording path.
use std::{error::Error, time::{Duration, Instant}};
use windows_capture::{capture::{Context, GraphicsCaptureApiHandler}, encoder::{AudioSettingsBuilder, ContainerSettingsBuilder, VideoEncoder, VideoSettingsBuilder, VideoSettingsSubType}, frame::Frame, graphics_capture_api::InternalCaptureControl, settings::{ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings, MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings}, window::Window};

type CaptureError = Box<dyn Error + Send + Sync>;
struct ControlledCapture { encoder: Option<VideoEncoder>, started: Instant }
impl GraphicsCaptureApiHandler for ControlledCapture {
    type Flags = (String, u32, u32);
    type Error = CaptureError;
    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        let (path, width, height) = ctx.flags;
        let encoder = VideoEncoder::new(VideoSettingsBuilder::new(width, height).sub_type(VideoSettingsSubType::H264).frame_rate(15), AudioSettingsBuilder::default().disabled(true), ContainerSettingsBuilder::default(), path)?;
        Ok(Self { encoder: Some(encoder), started: Instant::now() })
    }
    fn on_frame_arrived(&mut self, frame: &mut Frame, control: InternalCaptureControl) -> Result<(), Self::Error> {
        self.encoder.as_mut().ok_or("encoder already closed")?.send_frame(frame)?;
        if self.started.elapsed() >= Duration::from_secs(3) {
            self.encoder.take().ok_or("encoder already closed")?.finish()?;
            control.stop();
        }
        Ok(())
    }
}
/// Call only with an explicitly created test window and its known dimensions.
pub fn run(title: &str, output: String, width: u32, height: u32) -> Result<(), CaptureError> {
    let window = Window::from_name(title)?;
    let settings = Settings::new(window, CursorCaptureSettings::Default, DrawBorderSettings::Default, SecondaryWindowSettings::Default, MinimumUpdateIntervalSettings::Default, DirtyRegionSettings::Default, ColorFormat::Bgra8, (output, width, height));
    ControlledCapture::start(settings)?;
    Ok(())
}

pub mod audio;
pub mod transcription_fanout;
pub mod transcription_sender;
pub mod application_loopback;
pub mod transcription_session;
pub mod picker;

/// Explicit picker smoke test, video only. Does not implement the recording contract.
pub fn run_picker(output: String) -> Result<(), CaptureError> {
    picker::with_selection(None, |item| {
        let dimensions = item.Size()?;
        if dimensions.Width <= 0 || dimensions.Height <= 0 { return Err("Tamaño de captura inválido".into()); }
        let settings = Settings::new(picker::PickedItem(item), CursorCaptureSettings::Default, DrawBorderSettings::Default, SecondaryWindowSettings::Default, MinimumUpdateIntervalSettings::Default, DirtyRegionSettings::Default, ColorFormat::Bgra8, (output, dimensions.Width as u32, dimensions.Height as u32));
        ControlledCapture::start(settings)?;
        Ok(())
    })?.ok_or_else(|| "Windows no devolvió una selección".into())
}
pub mod av_probe;

mod segments;
mod splitter;
pub mod video_segments;
pub mod durable_probe;

#[cfg(test)] mod vendor_buffer_tests {
    use windows_capture::{frame::FrameBuffer,settings::ColorFormat};
    #[test] fn handles_reused_capacity_and_short_input() {
        let mut output=Vec::with_capacity(128); let mut raw=vec![1u8;40];
        let mut frame=FrameBuffer::new(&mut raw,&mut output,4,2,20,40,ColorFormat::Bgra8);
        assert_eq!(frame.as_nopadding_buffer().unwrap(),&[1u8;32]);
        let mut resized=vec![2u8;72];
        let mut frame=FrameBuffer::new(&mut resized,&mut output,4,3,24,72,ColorFormat::Bgra8);
        assert_eq!(frame.as_nopadding_buffer().unwrap(),&[2u8;48]);
        let mut short=vec![1u8;35];
        let mut frame=FrameBuffer::new(&mut short,&mut output,4,2,20,40,ColorFormat::Bgra8);
        assert!(frame.as_nopadding_buffer().is_err());
    }
}


pub mod window_choice;
pub mod cpu_probe;
