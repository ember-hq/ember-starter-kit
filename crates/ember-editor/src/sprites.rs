//! Sprite sheets as files (v0.3 F1, ADR-078): `.esprites` written back
//! with their comments, as Project Settings writes its files
//! (ADR-076). A changed sheet field is edited on its own line (added
//! before `clips` when missing); the clips are written one per line,
//! each under the comment lines that stood above it. The result is read
//! back; if it does not equal what was asked, the whole sheet is written
//! fresh under the file's first comment lines.

use crate::settings::{entry_lines, header, set_before, write_list};
use ember_scene::{SpriteClip, SpriteFrames};
use ember_servers::TextureFilter;

fn filter_text(f: TextureFilter) -> &'static str {
    match f {
        TextureFilter::Nearest => "Nearest",
        TextureFilter::Linear => "Linear",
    }
}

/// One clip on one line, as the format writes it.
pub fn clip_line(c: &SpriteClip) -> String {
    let frames: Vec<String> = c.frames.iter().map(u32::to_string).collect();
    let mut line = format!(
        "(name: {:?}, frames: [{}], fps: {:?}",
        c.name,
        frames.join(", "),
        c.fps
    );
    if !c.looping {
        line.push_str(", loop: false");
    }
    if c.color != ember_core::Color::WHITE {
        let k = c.color;
        line.push_str(&format!(
            ", color: ({:?}, {:?}, {:?}, {:?})",
            k.r, k.g, k.b, k.a
        ));
    }
    line.push(')');
    line
}

/// A clip's frames as people type them: `0, 1, 2` (`0-5` ranges too
/// when read back by [`parse_frames`]).
pub fn frames_text(frames: &[u32]) -> String {
    frames
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// `0, 1, 2` or `0-5, 8` into frame numbers; the message names the bad
/// part.
pub fn parse_frames(text: &str) -> Result<Vec<u32>, String> {
    let mut out = Vec::new();
    for part in text.split([',', ' ']).filter(|p| !p.trim().is_empty()) {
        let part = part.trim();
        let bad = || format!("{part:?} is not a frame number");
        match part.split_once('-') {
            Some((a, b)) => {
                let (a, b): (u32, u32) =
                    (a.parse().map_err(|_| bad())?, b.parse().map_err(|_| bad())?);
                if a <= b {
                    out.extend(a..=b);
                } else {
                    out.extend((b..=a).rev());
                }
            }
            None => out.push(part.parse().map_err(|_| bad())?),
        }
    }
    Ok(out)
}

/// The `.esprites` text for `after`, from the `original` file read as
/// `before`.
pub fn write_sprites(original: &str, before: &SpriteFrames, after: &SpriteFrames) -> String {
    let edited = edit(original, before, after);
    match edited {
        Some(text) if SpriteFrames::from_ron(&text).ok().as_ref() == Some(&clean(after)) => text,
        _ => format!("{}{}\n", header(original), after.to_ron().trim_end()),
    }
}

/// `f` as a file reads back: no loaded texture.
fn clean(f: &SpriteFrames) -> SpriteFrames {
    SpriteFrames {
        texture_id: None,
        ..f.clone()
    }
}

fn set(text: &str, key: &str, value: &str) -> Option<String> {
    set_before(text, key, value, "clips")
}

fn edit(original: &str, b: &SpriteFrames, a: &SpriteFrames) -> Option<String> {
    let mut text = original.to_string();
    let fields = [
        (
            "texture",
            format!("{:?}", b.texture),
            format!("{:?}", a.texture),
        ),
        (
            "filter",
            filter_text(b.filter).into(),
            filter_text(a.filter).into(),
        ),
        (
            "frame_size",
            format!("({:?}, {:?})", b.frame_size.x, b.frame_size.y),
            format!("({:?}, {:?})", a.frame_size.x, a.frame_size.y),
        ),
        ("columns", b.columns.to_string(), a.columns.to_string()),
        (
            "spacing",
            format!("{:?}", b.spacing),
            format!("{:?}", a.spacing),
        ),
        (
            "margin",
            format!("{:?}", b.margin),
            format!("{:?}", a.margin),
        ),
    ];
    for (key, before, after) in fields {
        if before != after {
            text = set(&text, key, &after)?;
        }
    }
    if a.clips != b.clips {
        // A clip as it was keeps its line as written.
        let written = entry_lines(original, "clips");
        let entries: Vec<(String, String)> = a
            .clips
            .iter()
            .map(|c| {
                let same = b.clip(&c.name) == Some(c);
                let line = written
                    .get(&c.name)
                    .filter(|_| same)
                    .cloned()
                    .unwrap_or_else(|| clip_line(c));
                (c.name.clone(), line)
            })
            .collect();
        text = write_list(&text, "clips", &entries)?;
    }
    Some(text)
}

/// How many frames the sheet holds, given its texture's pixel size.
pub fn frame_count(f: &SpriteFrames, texture: (u32, u32)) -> u32 {
    let step_x = f.frame_size.x + f.spacing;
    let step_y = f.frame_size.y + f.spacing;
    if step_x <= 0.0 || step_y <= 0.0 {
        return 0;
    }
    let fit = |size: u32, step: f32, frame: f32| {
        let room = size as f32 - 2.0 * f.margin + f.spacing;
        if room < frame {
            0
        } else {
            (room / step).floor() as u32
        }
    };
    let cols = fit(texture.0, step_x, f.frame_size.x).min(f.columns.max(1));
    let rows = fit(texture.1, step_y, f.frame_size.y);
    cols * rows
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOOR: &str = r#"// The doors.
(
    texture: "art/door.png",
    filter: Nearest,
    frame_size: (32.0, 44.0),
    columns: 5,
    clips: [
        // Closed.
        (name: "shut", frames: [0], fps: 1.0),
        (name: "open", frames: [1, 2, 3, 4], fps: 6.0),
    ],
)
"#;

    #[test]
    fn sheets_change_in_place_with_comments() {
        let before = SpriteFrames::from_ron(DOOR).unwrap();
        assert_eq!(write_sprites(DOOR, &before, &before), DOOR);
        let mut after = before.clone();
        after.columns = 4;
        after.spacing = 2.0;
        after.clips[0].fps = 2.5;
        after.clips[1].looping = false;
        after.clips.push(SpriteClip::new("slam", [4, 0], 12.0));
        let text = write_sprites(DOOR, &before, &after);
        assert_eq!(
            text,
            "// The doors.\n(\n    texture: \"art/door.png\",\n    filter: Nearest,\n    frame_size: (32.0, 44.0),\n    columns: 4,\n    spacing: 2.0,\n    clips: [\n        // Closed.\n        (name: \"shut\", frames: [0], fps: 2.5),\n        (name: \"open\", frames: [1, 2, 3, 4], fps: 6.0, loop: false),\n        (name: \"slam\", frames: [4, 0], fps: 12.0),\n    ],\n)\n"
        );
    }

    #[test]
    fn frames_typed_and_counted() {
        assert_eq!(
            parse_frames("0, 1,2  5-7, 9-8").unwrap(),
            [0, 1, 2, 5, 6, 7, 9, 8]
        );
        assert!(parse_frames("1, x").unwrap_err().contains("\"x\""));
        assert_eq!(frames_text(&[3, 4]), "3, 4");
        // spark.png: 8 columns of 24 px, spacing 2, margin 1.
        let f = SpriteFrames::new().with_sheet("s.png", glam::Vec2::splat(24.0), 8);
        let f = SpriteFrames {
            spacing: 2.0,
            margin: 1.0,
            ..f
        };
        assert_eq!(frame_count(&f, (8 * 26 + 1, 8 * 26 + 1)), 64);
    }
}
