//! `AudioPlayer` and `MusicPlayer`: sound nodes (ADR-069).
//!
//! Other nodes reach a player through the tree, where they cannot lend
//! it the `AudioServer`: `play` and `stop` are requests the player
//! carries out in its own next `process` (the same frame if it runs
//! later in the pass).

use crate::{Node, NodeContext};
use ember_assets::{AudioClip, Handle};
use ember_macros::Node;
use ember_servers::{AudioClipId, SoundId};

/// Plays one sound clip. `stream` is an asset path (WAV, Ogg, MP3)
/// loaded in `ready` through the loop's `AssetServer`; `autoplay` plays
/// it once ready. Each [`Self::play`] starts a new playback (sounds
/// overlap); [`Self::stop`] stops the last one.
#[derive(Node, Debug, Clone)]
#[class_name = "AudioPlayer"]
pub struct AudioPlayer {
    name: String,
    /// The sound file it plays: WAV, Ogg or MP3, from the project.
    #[export]
    pub stream: String,
    /// How loud it plays: 0 is silent, 1 is the file's own level.
    #[export]
    pub volume: f32,
    /// How fast and high it plays: 1 is normal, 2 an octave up, 0.5 an octave
    /// down.
    #[export]
    pub pitch: f32,
    /// Plays the sound once, as soon as it has loaded.
    #[export]
    pub autoplay: bool,
    clip: Option<AudioClipId>,
    /// Keeps the loaded clip cached.
    handle: Option<Handle<AudioClip>>,
    sound: Option<SoundId>,
    requests: Vec<Request>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Request {
    Play,
    Stop,
}

impl Default for AudioPlayer {
    fn default() -> Self {
        Self {
            name: "AudioPlayer".into(),
            stream: String::new(),
            volume: 1.0,
            pitch: 1.0,
            autoplay: false,
            clip: None,
            handle: None,
            sound: None,
            requests: Vec::new(),
        }
    }
}

impl AudioPlayer {
    pub fn new(stream: &str) -> Self {
        Self {
            stream: stream.into(),
            ..Self::default()
        }
    }

    pub fn named(mut self, name: &str) -> Self {
        self.name = name.into();
        self
    }

    /// Use a loaded clip (a game without an `AssetServer`).
    pub fn with_clip(mut self, clip: AudioClipId) -> Self {
        self.clip = Some(clip);
        self
    }

    pub fn clip(&self) -> Option<AudioClipId> {
        self.clip
    }

    /// Play the clip from the start (carried out in `process`).
    pub fn play(&mut self) {
        self.requests.push(Request::Play);
    }

    /// Stop the last playback (carried out in `process`).
    pub fn stop(&mut self) {
        self.requests.push(Request::Stop);
    }

    /// The last playback started, until stopped.
    pub fn sound(&self) -> Option<SoundId> {
        self.sound
    }

    /// Play or stop now, with the context's `AudioServer`.
    pub fn play_now(&mut self, ctx: &mut NodeContext) {
        if let Some(clip) = self.clip {
            let sound = ctx.audio().play(clip, self.volume, self.pitch);
            // Only the last playback is tied to the node, so the list
            // stays one long however often it plays.
            if let Some(old) = self.sound {
                ctx.release_sound(old);
            }
            ctx.own_sound(sound);
            self.sound = Some(sound);
        }
    }

    pub fn stop_now(&mut self, ctx: &mut NodeContext) {
        if let Some(sound) = self.sound.take() {
            ctx.audio().stop(sound);
            ctx.release_sound(sound);
        }
    }
}

impl Node for AudioPlayer {
    fn wants_physics_process(&self) -> bool {
        false
    }
    fn ready(&mut self, ctx: &mut NodeContext) {
        if self.clip.is_none() && !self.stream.is_empty() {
            let path = self.stream.clone();
            if let Some(handle) = super::load_clip(ctx, &self.name, &path) {
                self.clip = Some(handle.get().id);
                self.handle = Some(handle);
            }
        }
        if self.autoplay {
            self.play();
        }
    }

    fn process(&mut self, _dt: f32, ctx: &mut NodeContext) {
        for request in std::mem::take(&mut self.requests) {
            match request {
                Request::Play => self.play_now(ctx),
                Request::Stop => self.stop_now(ctx),
            }
        }
    }
}

/// Loops a music clip, fading in over `fade_in` seconds and out over
/// `fade_out` (`0` cuts). `stream` is an asset path loaded in `ready`
/// through the loop's `AssetServer`; `autoplay` starts it once ready. On
/// the web a clip decodes in the background: playback waits until it is
/// ready, so the start is not lost. One playback at a time: [`Self::play`]
/// while playing does nothing. The music stops when the node leaves the
/// tree (a scene change, a despawn).
///
/// `volume` can change while it plays (v0.4 Q2): a script or a `Tween`
/// brings an instrument in and out. Players with the same `sync` name
/// start together, once every one asked to play has its clip ready, so
/// the layers of one piece stay in time.
#[derive(Node, Debug, Clone)]
#[class_name = "MusicPlayer"]
pub struct MusicPlayer {
    name: String,
    /// The music file it loops: WAV, Ogg or MP3, from the project.
    #[export]
    pub stream: String,
    /// How loud it plays: 0 is silent, 1 is the file's own level. It can change
    /// while it plays.
    #[export]
    pub volume: f32,
    /// Seconds it takes to fade in when it starts. 0 starts at full volume.
    #[export]
    pub fade_in: f32,
    /// Seconds it takes to fade out when it stops. 0 cuts it at once.
    #[export]
    pub fade_out: f32,
    /// Starts the music as soon as it has loaded.
    #[export]
    pub autoplay: bool,
    /// A name shared by the players of one piece. Players with the same name
    /// start together, so the layers stay in time. Empty: starts alone.
    #[export]
    pub sync: String,
    clip: Option<AudioClipId>,
    /// Keeps the loaded clip cached.
    handle: Option<Handle<AudioClip>>,
    sound: Option<SoundId>,
    /// Wanted on (`play`) or off (`stop`).
    wanted: bool,
    /// The fade level, 0..1, times `volume`.
    level: f32,
    /// The volume the backend was last given.
    applied: f32,
}

impl Default for MusicPlayer {
    fn default() -> Self {
        Self {
            name: "MusicPlayer".into(),
            stream: String::new(),
            volume: 1.0,
            fade_in: 0.0,
            fade_out: 0.0,
            autoplay: false,
            sync: String::new(),
            clip: None,
            handle: None,
            sound: None,
            wanted: false,
            level: 0.0,
            applied: 0.0,
        }
    }
}

impl MusicPlayer {
    pub fn new(stream: &str) -> Self {
        Self {
            stream: stream.into(),
            ..Self::default()
        }
    }

    pub fn named(mut self, name: &str) -> Self {
        self.name = name.into();
        self
    }

    /// Use a loaded clip (a game without an `AssetServer`).
    pub fn with_clip(mut self, clip: AudioClipId) -> Self {
        self.clip = Some(clip);
        self
    }

    /// Start (fading in) from the next `process`.
    pub fn play(&mut self) {
        self.wanted = true;
    }

    /// Stop (fading out) from the next `process`.
    pub fn stop(&mut self) {
        self.wanted = false;
    }

    /// Playing or about to: [`Self::play`] was called and not stopped.
    pub fn is_playing(&self) -> bool {
        self.wanted
    }

    /// The loop's playback while it sounds (fading out included).
    pub fn sound(&self) -> Option<SoundId> {
        self.sound
    }

    /// The fade level, 0 (silent) to 1 (`volume`).
    pub fn level(&self) -> f32 {
        self.level
    }

    /// Tell the backend the volume, if it changed.
    fn apply_volume(&mut self, sound: SoundId, ctx: &mut NodeContext) {
        let volume = self.volume * self.level;
        if volume != self.applied {
            ctx.audio().set_volume(sound, volume);
            self.applied = volume;
        }
    }

    /// Every player of the same `sync` name asked to play can start. A
    /// clip that failed to load keeps nobody waiting.
    fn others_ready(&self, ctx: &mut NodeContext) -> bool {
        if self.sync.is_empty() {
            return true;
        }
        let clips: Vec<AudioClipId> = ctx
            .tree()
            .iter()
            .filter_map(|(_, n)| n.as_any().downcast_ref::<MusicPlayer>())
            .filter(|m| m.sync == self.sync && m.wanted && m.sound.is_none())
            .filter_map(|m| m.clip)
            .collect();
        clips.into_iter().all(|c| ctx.audio().is_clip_ready(c))
    }

    /// One fade step: `level` moved toward `target` by `dt` over
    /// `seconds` (`0` jumps).
    fn step(level: f32, target: f32, dt: f32, seconds: f32) -> f32 {
        if seconds <= 0.0 {
            return target;
        }
        let step = dt / seconds;
        if level < target {
            (level + step).min(target)
        } else {
            (level - step).max(target)
        }
    }
}

impl Node for MusicPlayer {
    fn wants_physics_process(&self) -> bool {
        false
    }
    fn ready(&mut self, ctx: &mut NodeContext) {
        if self.clip.is_none() && !self.stream.is_empty() {
            let path = self.stream.clone();
            if let Some(handle) = super::load_clip(ctx, &self.name, &path) {
                self.clip = Some(handle.get().id);
                self.handle = Some(handle);
            }
        }
        if self.autoplay {
            self.play();
        }
    }

    fn process(&mut self, dt: f32, ctx: &mut NodeContext) {
        match (self.wanted, self.sound) {
            (true, None) => {
                let Some(clip) = self.clip else { return };
                if !ctx.audio().is_clip_ready(clip) || !self.others_ready(ctx) {
                    return;
                }
                self.level = if self.fade_in > 0.0 { 0.0 } else { 1.0 };
                let volume = self.volume * self.level;
                let sound = ctx.audio().play_looped(clip, volume);
                ctx.own_sound(sound);
                self.sound = Some(sound);
                self.applied = volume;
            }
            (true, Some(sound)) => {
                self.level = Self::step(self.level, 1.0, dt, self.fade_in);
                self.apply_volume(sound, ctx);
            }
            (false, Some(sound)) => {
                self.level = Self::step(self.level, 0.0, dt, self.fade_out);
                if self.level <= 0.0 {
                    ctx.audio().stop(sound);
                    ctx.release_sound(sound);
                    self.sound = None;
                } else {
                    self.apply_volume(sound, ctx);
                }
            }
            _ => {}
        }
    }
}
