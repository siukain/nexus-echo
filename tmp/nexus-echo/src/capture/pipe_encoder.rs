//! A single raw BGRA stream per segment. The next process waits for input.
use super::{CaptureError, VideoEncoder};
use std::{
    io::{self, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Arc, mpsc},
    thread,
};

pub enum Encoder {
    Media(VideoEncoder),
    Pipe(Pipe),
}
pub struct Pipe {
    child: Option<Child>,
    frames: Option<mpsc::SyncSender<Arc<Vec<u8>>>>,
    writer: Option<thread::JoinHandle<io::Result<()>>>,
}
impl Drop for Pipe {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.frames.take();
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}
impl Encoder {
    pub fn pipe(path: PathBuf, dimensions: (u32, u32), nvenc: bool) -> io::Result<Self> {
        let (w, h) = dimensions;
        let mut cmd = Command::new("ffmpeg");
        cmd.creation_flags(0x08000000).args([
            "-v",
            "error",
            "-f",
            "rawvideo",
            "-threads",
            "1",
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
        if nvenc {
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
        let mut pipe = Pipe {
            frames: None,
            writer: None,
            child: Some(
                cmd.arg("-n")
                    .arg(&path)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .spawn()?,
            ),
        };
        let mut stdin = pipe
            .child
            .as_mut()
            .and_then(|p| p.stdin.take())
            .ok_or_else(|| io::Error::other("Entrada de video cerrada"))?;
        // Never hold the WGC frame lock across a blocking OS pipe write.
        // Static frames share the same storage even if FFmpeg is briefly busy.
        let (tx, rx) = mpsc::sync_channel::<Arc<Vec<u8>>>(6);
        pipe.frames = Some(tx);
        pipe.writer = Some(thread::Builder::new().spawn(move || {
            for pixels in rx {
                stdin.write_all(&pixels)?;
            }
            Ok(())
        })?);
        Ok(Self::Pipe(pipe))
    }
    pub fn send_frame_buffer(
        &mut self,
        pixels: &Arc<Vec<u8>>,
        now: i64,
    ) -> Result<(), CaptureError> {
        match self {
            Self::Media(inner) => {
                inner.send_frame_buffer(pixels, now)?;
                Ok(())
            }
            Self::Pipe(pipe) => {
                pipe.frames
                    .as_ref()
                    .ok_or("Entrada de video cerrada")?
                    .try_send(Arc::clone(pixels))
                    .map_err(|err| match err {
                        mpsc::TrySendError::Full(_) => "Cola de video llena",
                        mpsc::TrySendError::Disconnected(_) => "FFmpeg cerró la entrada de video",
                    })?;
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
                pipe.frames.take();
                pipe.writer
                    .take()
                    .ok_or("Falta escritor de video")?
                    .join()
                    .map_err(|_| "Escritor de video interrumpido")??;
                let Some(child) = pipe.child.as_mut() else {
                    return Err("Sin fotogramas".into());
                };

                if !child.wait()?.success() {
                    return Err(io::Error::other("El codificador no completó el segmento").into());
                }
                pipe.child.take();
                Ok(())
            }
        }
    }
}
