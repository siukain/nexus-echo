//! One bounded raw BGRA input stream per segment. Do not allocate an encoder
//! for a speculative next segment until the first frame is actually ready.
use super::{CaptureError, VideoEncoder};
use std::{
    io::{self, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
};

pub enum Encoder {
    Media(VideoEncoder),
    Pipe(Pipe),
}
pub struct Pipe {
    path: PathBuf,
    dimensions: (u32, u32),
    child: Option<Child>,
    nvenc: bool,
}
impl Drop for Pipe {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
impl Encoder {
    pub fn pipe(path: PathBuf, dimensions: (u32, u32), nvenc: bool) -> Self {
        Self::Pipe(Pipe {
            path,
            dimensions,
            child: None,
            nvenc,
        })
    }
    pub fn send_frame_buffer(&mut self, pixels: &[u8], now: i64) -> Result<(), CaptureError> {
        match self {
            Self::Media(inner) => {
                inner.send_frame_buffer(pixels, now)?;
                Ok(())
            }
            Self::Pipe(pipe) => {
                if pipe.child.is_none() {
                    let (w, h) = pipe.dimensions;
                    let mut cmd = Command::new("ffmpeg");
                    cmd.creation_flags(0x08000000).args([
                        "-v",
                        "error",
                        "-f",
                        "rawvideo",
                        "-pixel_format",
                        "bgra",
                        "-video_size",
                        &format!("{w}x{h}"),
                        "-framerate",
                        "15",
                        "-i",
                        "pipe:0",
                        "-an",
                        "-filter_threads",
                        "1",
                        "-vf",
                        "vflip,format=yuv420p",
                        "-threads",
                        "1",
                    ]);
                    if pipe.nvenc {
                        cmd.args([
                            "-c:v",
                            "h264_nvenc",
                            "-preset",
                            "p1",
                            "-tune",
                            "ll",
                            "-bf",
                            "0",
                            "-b:v",
                            "1500k",
                        ]);
                    } else {
                        cmd.args([
                            "-c:v",
                            "libx264",
                            "-preset",
                            "ultrafast",
                            "-tune",
                            "zerolatency",
                            "-crf",
                            "23",
                        ]);
                    }
                    pipe.child = Some(
                        cmd.arg("-n")
                            .arg(&pipe.path)
                            .stdin(Stdio::piped())
                            .stdout(Stdio::null())
                            .spawn()?,
                    );
                }
                let stdin = pipe
                    .child
                    .as_mut()
                    .and_then(|p| p.stdin.as_mut())
                    .ok_or("Entrada de video cerrada")?;
                stdin.write_all(pixels)?;
                Ok(())
            }
        }
    }
    pub fn finish(self) -> Result<(), CaptureError> {
        match self {
            Self::Media(inner) => {
                inner.finish()?;
                Ok(())
            }
            Self::Pipe(mut pipe) => {
                let Some(mut child) = pipe.child.take() else {
                    return Err("Sin fotogramas".into());
                };
                drop(child.stdin.take());
                if !child.wait()?.success() {
                    return Err(io::Error::other("El codificador no completó el segmento").into());
                }
                Ok(())
            }
        }
    }
}
