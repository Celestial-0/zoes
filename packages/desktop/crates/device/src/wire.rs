//! zoes-device's stream protocol: binary frames `[flags][seq u32 BE][AVCC]`, JSON text both ways.

use serde::Deserialize;
use serde_json::{Value, json};

pub struct Frame<'a> {
    pub key: bool,
    pub seq: u32,
    pub avcc: &'a [u8],
}

pub fn frame(b: &[u8]) -> Option<Frame<'_>> {
    let (&flags, rest) = b.split_first()?;
    let (seq, avcc) = rest.split_first_chunk::<4>()?;
    Some(Frame { key: flags & 1 == 1, seq: u32::from_be_bytes(*seq), avcc })
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Default)]
pub struct Screen {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, PartialEq)]
pub enum Message {
    Device {
        name: String,
        screen: Screen,
        /// Whether the stream takes `size`: one before it answers that it isn't input.
        sized: bool,
    },
    /// `avcc` is the decoder configuration record the frames that follow need.
    Config {
        avcc: Vec<u8>,
    },
    Stats(Stats),
    Error(String),
    Other,
}

/// How the stream is doing, as zoes-device reports it about once a second.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Stats {
    pub fps: f32,
    pub bitrate: u32,
    pub delay_ms: u32,
    pub dropped: u32,
}

pub fn message(text: &str) -> Message {
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Raw {
        r#type: String,
        info: Info,
        screen: Screen,
        features: Features,
        description: String,
        message: String,
    }
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Info {
        name: String,
    }
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Features {
        size: bool,
    }
    let Ok(raw) = serde_json::from_str::<Raw>(text) else { return Message::Other };
    match raw.r#type.as_str() {
        "stats" => serde_json::from_str(text).map_or(Message::Other, Message::Stats),
        "device" => Message::Device { name: raw.info.name, screen: raw.screen, sized: raw.features.size },
        "config" => {
            use base64::Engine;
            match base64::engine::general_purpose::STANDARD.decode(raw.description) {
                Ok(avcc) => Message::Config { avcc },
                Err(_) => Message::Other,
            }
        }
        "error" => Message::Error(raw.message),
        _ => Message::Other,
    }
}

/// The parameter sets in an avcC record, and how many bytes prefix each NAL unit in a frame.
#[derive(Debug, PartialEq)]
pub struct ParameterSets {
    pub sets: Vec<Vec<u8>>,
    pub length_size: usize,
}

pub fn parameter_sets(avcc: &[u8]) -> Option<ParameterSets> {
    let length_size = (*avcc.get(4)? & 3) as usize + 1;
    let mut at = 5;
    let mut sets = Vec::new();
    for mask in [0x1f, 0xff] {
        let count = (*avcc.get(at)? & mask) as usize;
        at += 1;
        for _ in 0..count {
            let len = u16::from_be_bytes([*avcc.get(at)?, *avcc.get(at + 1)?]) as usize;
            sets.push(avcc.get(at + 2..at + 2 + len)?.to_vec());
            at += 2 + len;
        }
    }
    Some(ParameterSets { sets, length_size })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Phase {
    Down,
    Move,
    Up,
}

/// What the viewer sends. Touches are fractions of the screen from its top left.
#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    Touch {
        phase: Phase,
        x: f32,
        y: f32,
    },
    Press(&'static str),
    Key {
        code: String,
        down: bool,
    },
    Text(String),
    /// Android only for now: zoes-device rotates iOS but its picture and touches stay portrait.
    Rotate(&'static str),
    /// Stops the video while the device can't be seen; input still goes through.
    Pause,
    Resume,
}

impl Input {
    pub fn json(&self) -> Value {
        match self {
            Input::Touch { phase, x, y } => {
                let phase = match phase {
                    Phase::Down => "down",
                    Phase::Move => "move",
                    Phase::Up => "up",
                };
                json!({"type": "touch", "phase": phase, "x": x.clamp(0.0, 1.0), "y": y.clamp(0.0, 1.0)})
            }
            Input::Press(button) => json!({"type": "press", "button": button}),
            Input::Key { code, down } => json!({"type": "key", "code": code, "down": down}),
            Input::Text(text) => json!({"type": "type", "text": text}),
            Input::Rotate(orientation) => json!({"type": "rotate", "orientation": orientation}),
            Input::Pause => json!({"type": "pause"}),
            Input::Resume => json!({"type": "resume"}),
        }
    }
}

pub fn ack(seq: u32) -> Value {
    json!({"type": "ack", "seq": seq, "backlog": 0})
}

/// How many pixels long the picture is drawn, so no larger one is encoded.
pub fn size(long: u32) -> Value {
    json!({"type": "size", "long": long})
}

pub fn keyframe() -> Value {
    json!({"type": "keyframe"})
}

/// The stream's WebSocket address for a device, from the page's address pocketd hands out.
pub fn stream_url(page: &str, device: &str, bitrate: u32) -> String {
    let base = page.split(['?', '#']).next().unwrap_or(page);
    let base = base.replacen("http://", "ws://", 1).replacen("https://", "wss://", 1);
    let sep = if base.ends_with('/') { "" } else { "/" };
    format!("{base}{sep}api/devices/{device}/stream?bitrate={bitrate}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_carries_its_key_flag_sequence_and_payload() {
        let f = frame(&[1, 0, 0, 1, 2, 9, 9]).expect("frame");
        assert!(f.key);
        assert_eq!(f.seq, 258);
        assert_eq!(f.avcc, &[9, 9]);
        assert!(frame(&[0, 0, 0]).is_none());
    }

    #[test]
    fn config_decodes_its_record_and_device_names_its_screen() {
        assert_eq!(message(r#"{"type":"config","codec":"avc1","description":"AQID"}"#), Message::Config { avcc: vec![1, 2, 3] });
        assert_eq!(
            message(r#"{"type":"device","info":{"name":"iPhone 17"},"screen":{"width":1206,"height":2622}}"#),
            Message::Device { name: "iPhone 17".into(), screen: Screen { width: 1206, height: 2622 }, sized: false }
        );
        assert!(matches!(message(r#"{"type":"device","features":{"size":true}}"#), Message::Device { sized: true, .. }));
        assert_eq!(message("not json"), Message::Other);
        assert_eq!(
            message(r#"{"type":"stats","bitrate":6000000,"scale":1,"fps":59.5,"delayMs":12,"dropped":2}"#),
            Message::Stats(Stats { fps: 59.5, bitrate: 6_000_000, delay_ms: 12, dropped: 2 })
        );
    }

    #[test]
    fn an_avcc_record_yields_its_sps_and_pps() {
        let avcc = [1, 0x64, 0, 0x1f, 0xff, 0xe1, 0, 2, 0x67, 0x64, 1, 0, 1, 0x68];
        assert_eq!(parameter_sets(&avcc), Some(ParameterSets { sets: vec![vec![0x67, 0x64], vec![0x68]], length_size: 4 }));
        assert_eq!(parameter_sets(&avcc[..9]), None);
    }

    #[test]
    fn touches_stay_on_the_screen() {
        let v = Input::Touch { phase: Phase::Move, x: 1.4, y: -0.2 }.json();
        assert_eq!((v["x"].as_f64(), v["y"].as_f64(), v["phase"].as_str()), (Some(1.0), Some(0.0), Some("move")));
    }

    #[test]
    fn the_stream_lives_under_the_page() {
        assert_eq!(stream_url("http://127.0.0.1:7/sim/t/?theme=dark", "ABC", 8_000_000), "ws://127.0.0.1:7/sim/t/api/devices/ABC/stream?bitrate=8000000");
    }
}
