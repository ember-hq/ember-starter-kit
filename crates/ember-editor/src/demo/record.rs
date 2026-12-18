//! Recording a demo (`make demo-record`): each frame the window shows,
//! as the viewer sees it (overlay included).
//!
//! With `ffmpeg` on the PATH the frames go straight into it and come
//! out as `<name>.mp4` (H.264, 30 frames a second); without it they are
//! kept as numbered PNG files in `<name>-frames/`, and the run says how
//! to make a video of them later. The demo's clock steps 1/30 s a frame
//! while recording, so the video plays at the demo's own pace however
//! slow the capture is.

use ember_core::Image;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};

/// Frames a second of a recording.
pub const FPS: u32 = 30;

enum Sink {
    /// Not started: the first frame gives the size.
    Waiting,
    Ffmpeg {
        child: Child,
        stdin: Option<ChildStdin>,
        size: (u32, u32),
    },
    Pngs(PathBuf),
    /// Something failed; said once.
    Off,
}

pub struct Recorder {
    dir: PathBuf,
    name: String,
    sink: Sink,
    frames: u64,
}

/// `ffmpeg` runs here.
pub fn has_ffmpeg() -> bool {
    Command::new("ffmpeg")
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

impl Recorder {
    /// Frames of the demo `name` go to `dir` (made if missing).
    pub fn new(dir: &Path, name: &str) -> Self {
        Self {
            dir: dir.to_path_buf(),
            name: name.to_string(),
            sink: Sink::Waiting,
            frames: 0,
        }
    }

    pub fn video_path(&self) -> PathBuf {
        self.dir.join(format!("{}.mp4", self.name))
    }

    fn start(&mut self, size: (u32, u32)) -> Sink {
        if let Err(e) = std::fs::create_dir_all(&self.dir) {
            eprintln!("demo: {}: {e}", self.dir.display());
            return Sink::Off;
        }
        if has_ffmpeg() {
            let out = self.video_path();
            let spawned = Command::new("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "rawvideo",
                    "-pix_fmt",
                    "rgba",
                ])
                .args(["-s", &format!("{}x{}", size.0, size.1)])
                .args(["-r", &FPS.to_string(), "-i", "-"])
                .args(["-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2"])
                .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "18"])
                .arg(&out)
                .stdin(Stdio::piped())
                .spawn();
            match spawned {
                Ok(mut child) => {
                    let stdin = child.stdin.take();
                    eprintln!("demo: recording to {}", out.display());
                    return Sink::Ffmpeg { child, stdin, size };
                }
                Err(e) => eprintln!("demo: ffmpeg did not start ({e}); keeping PNG frames"),
            }
        } else {
            eprintln!(
                "demo: ffmpeg is not on the PATH, so no video is made: the frames are kept as PNG files"
            );
        }
        let frames = self.dir.join(format!("{}-frames", self.name));
        let _ = std::fs::remove_dir_all(&frames);
        eprintln!("demo: frames go to {}", frames.display());
        Sink::Pngs(frames)
    }

    /// Add one frame.
    pub fn frame(&mut self, image: &Image) {
        let size = (image.width(), image.height());
        if matches!(self.sink, Sink::Waiting) {
            self.sink = self.start(size);
        }
        self.frames += 1;
        match &mut self.sink {
            Sink::Ffmpeg {
                stdin: Some(stdin),
                size: want,
                ..
            } => {
                // A frame of another size (the window resized) is left out.
                if *want == size && stdin.write_all(image.as_bytes()).is_err() {
                    eprintln!("demo: ffmpeg stopped taking frames");
                    self.sink = Sink::Off;
                }
            }
            Sink::Pngs(dir) => {
                let path = dir.join(format!("{:05}.png", self.frames));
                if let Err(e) = crate::pictures::save_png(image, &path) {
                    eprintln!("demo: {e}");
                    self.sink = Sink::Off;
                }
            }
            _ => {}
        }
    }

    /// Close the video (or say where the frames are).
    pub fn finish(&mut self) {
        match std::mem::replace(&mut self.sink, Sink::Off) {
            Sink::Ffmpeg {
                mut child, stdin, ..
            } => {
                drop(stdin);
                match child.wait() {
                    Ok(s) if s.success() => {
                        eprintln!("demo: video saved: {}", self.video_path().display());
                    }
                    _ => eprintln!("demo: ffmpeg failed; no video"),
                }
            }
            Sink::Pngs(dir) => eprintln!(
                "demo: {} frames in {} (ffmpeg -r {FPS} -i {}/%05d.png -pix_fmt yuv420p {}.mp4 makes a video)",
                self.frames,
                dir.display(),
                dir.display(),
                self.name
            ),
            _ => {}
        }
    }
}
