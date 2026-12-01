//! The OS2L wire format (Open Sound to Light, <https://os2l.org>): decoding of
//! what DJ software such as VirtualDJ sends, and the feedback sent back.
//! Never panics on hostile input.
//!
//! The stream is TCP carrying JSON objects one after the other, with nothing in
//! between that can be relied on: [`Decoder`] splits it.

use serde_json::Value;

use crate::mapping::InputEvent;

/// A longer object is not an OS2L message: it is discarded, so that a stream
/// gone wrong cannot grow without bound.
pub const MAX_MESSAGE: usize = 4096;
/// The rest of a longer object is skipped for at most this much: one that never
/// ends must not take the stream with it.
const MAX_SKIPPED: usize = 16 * MAX_MESSAGE;
/// How a message starts. No string of a valid object holds it, so in a dropped
/// one it shows that the object was cut short and a new message begins.
const MESSAGE_START: &[u8] = br#"{"evt""#;

/// A message from the DJ software.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// `btn`: a named button pressed or released.
    Button {
        name: String,
        /// Empty when the message has none.
        page: String,
        on: bool,
    },
    /// `cmd`: a numbered command with its parameter, a percentage (0..=100).
    Command { id: u32, param: f64 },
    /// `beat`: a beat of the song is falling now.
    Beat {
        bpm: f64,
        /// Number of the beat; negative before the first of the grid.
        pos: i64,
        /// The tempo or the phase changed since the previous one.
        change: bool,
    },
}

impl Message {
    /// The input event of a button or a command (a beat is not one: it feeds
    /// the musical clock).
    pub fn into_event(self) -> Option<InputEvent> {
        match self {
            Message::Button { name, page, on } => Some(InputEvent::Os2lButton { name, page, on }),
            Message::Command { id, param } => Some(InputEvent::Os2lCmd {
                id,
                value: (param / 100.0).clamp(0.0, 1.0) as f32,
            }),
            Message::Beat { .. } => None,
        }
    }
}

/// Splits the byte stream of one connection into messages.
#[derive(Debug, Default)]
pub struct Decoder {
    /// The object being received.
    object: Vec<u8>,
    /// Braces open in it (0: between objects).
    depth: usize,
    in_string: bool,
    escaped: bool,
    /// The bytes skipped of an object that is too long; `None` while the object
    /// is being kept.
    skipped: Option<usize>,
    /// How much of [`MESSAGE_START`] the last bytes are.
    matched: usize,
}

impl Decoder {
    /// Takes the next bytes of the stream and returns the messages completed
    /// by them. What is between objects, and objects that are not OS2L
    /// messages, are ignored.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Message> {
        let mut out = Vec::new();
        for &byte in bytes {
            self.matched = if MESSAGE_START.get(self.matched) == Some(&byte) {
                self.matched + 1
            } else {
                usize::from(byte == b'{')
            };
            if self.depth == 0 {
                if byte == b'{' {
                    self.depth = 1;
                    self.object.push(byte);
                }
                continue;
            }
            if self.skipped.is_none() {
                self.object.push(byte);
            }
            if self.escaped {
                self.escaped = false;
            } else if self.in_string {
                match byte {
                    b'\\' => self.escaped = true,
                    b'"' => self.in_string = false,
                    _ => {}
                }
            } else {
                match byte {
                    b'"' => self.in_string = true,
                    b'{' => self.depth = self.depth.saturating_add(1),
                    b'}' => self.depth = self.depth.saturating_sub(1),
                    _ => {}
                }
            }
            if self.depth == 0 {
                if self.skipped.is_none() {
                    out.extend(parse(&self.object));
                }
                self.reset();
            } else if let Some(skipped) = self.skipped {
                if self.matched == MESSAGE_START.len() {
                    self.reset();
                    self.object.extend_from_slice(MESSAGE_START);
                    self.depth = 1;
                } else if skipped >= MAX_SKIPPED {
                    self.reset();
                } else {
                    self.skipped = Some(skipped + 1);
                }
            } else if self.object.len() >= MAX_MESSAGE {
                // Its strings and braces are still followed, to find its end.
                self.object.clear();
                self.skipped = Some(0);
            }
        }
        out
    }

    fn reset(&mut self) {
        self.object.clear();
        self.depth = 0;
        self.in_string = false;
        self.escaped = false;
        self.skipped = None;
    }
}

/// Decodes one JSON object. Fields are read leniently (numbers may come as
/// strings), as the reference implementation does; `None` for anything that is
/// not a complete message of a known kind.
pub fn parse(object: &[u8]) -> Option<Message> {
    let v: Value = serde_json::from_slice(object).ok()?;
    let text = |key: &str| v.get(key).and_then(Value::as_str);
    let number = |key: &str| {
        let n = match v.get(key)? {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => s.trim().parse().ok(),
            _ => None,
        };
        n.filter(|n| n.is_finite())
    };
    // `true`, `false`, `"on"`, `"off"` and the like.
    let flag = |key: &str| match v.get(key)? {
        Value::Bool(b) => Some(*b),
        Value::String(s) => {
            Some(!(s.eq_ignore_ascii_case("off") || s.eq_ignore_ascii_case("false")))
        }
        _ => None,
    };
    match text("evt")? {
        "btn" => Some(Message::Button {
            name: text("name").filter(|n| !n.is_empty())?.to_owned(),
            page: text("page").unwrap_or_default().to_owned(),
            // A button without a state counts as pressed.
            on: flag("state").unwrap_or(true),
        }),
        "cmd" => {
            let id = number("id")?;
            let whole = id.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&id);
            whole.then_some(Message::Command {
                id: id as u32,
                param: number("param")?,
            })
        }
        "beat" => Some(Message::Beat {
            bpm: number("bpm").filter(|b| *b > 0.0)?,
            pos: number("pos")?.round() as i64,
            change: flag("change").unwrap_or(false),
        }),
        _ => None,
    }
}

/// The `feedback` message that lights, or darkens, a button of the software.
pub fn feedback(name: &str, page: &str, on: bool) -> Vec<u8> {
    let mut message = serde_json::json!({
        "evt": "feedback",
        "name": name,
        "state": if on { "on" } else { "off" },
    });
    if !page.is_empty() {
        if let Some(object) = message.as_object_mut() {
            object.insert("page".into(), page.into());
        }
    }
    message.to_string().into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn button(name: &str, on: bool) -> Message {
        Message::Button {
            name: name.into(),
            page: String::new(),
            on,
        }
    }

    #[test]
    fn decodes_the_messages_of_the_specification() {
        let mut d = Decoder::default();
        assert_eq!(
            d.push(br#"{"evt":"btn","name":"blackout","state":"on"}"#),
            vec![button("blackout", true)]
        );
        assert_eq!(
            d.push(br#"{"evt":"btn","page":"fx","name":"strobe","state":"off"}"#),
            vec![Message::Button {
                name: "strobe".into(),
                page: "fx".into(),
                on: false
            }]
        );
        assert_eq!(
            d.push(br#"{"evt":"cmd","id":42,"param":100.0}"#),
            vec![Message::Command {
                id: 42,
                param: 100.0
            }]
        );
        assert_eq!(
            d.push(br#"{"evt":"beat","change":false,"pos":42,"bpm":120.0,"strength":11.8}"#),
            vec![Message::Beat {
                bpm: 120.0,
                pos: 42,
                change: false
            }]
        );
    }

    #[test]
    fn splits_objects_that_come_together_or_in_pieces() {
        let stream =
            br#"{"evt":"btn","name":"a","state":"on"}{"evt":"btn","name":"b","state":"off"}
 {"evt":"cmd","id":1,"param":50}"#;
        let expected = vec![
            button("a", true),
            button("b", false),
            Message::Command { id: 1, param: 50.0 },
        ];
        assert_eq!(Decoder::default().push(stream), expected);
        // One byte at a time.
        let mut d = Decoder::default();
        let got: Vec<Message> = stream.iter().flat_map(|b| d.push(&[*b])).collect();
        assert_eq!(got, expected);
    }

    #[test]
    fn braces_and_quotes_in_names_do_not_split_a_message() {
        let mut d = Decoder::default();
        assert_eq!(
            d.push(r#"{"evt":"btn","name":"a}{\"b\\","state":"on"}"#.as_bytes()),
            vec![button("a}{\"b\\", true)]
        );
        // Names are UTF-8, even split between two reads.
        let bytes = r#"{"evt":"btn","name":"città","state":"on"}"#.as_bytes();
        let cut = bytes.iter().position(|b| *b > 127).unwrap_or(0) + 1;
        let (a, b) = bytes.split_at(cut);
        assert!(d.push(a).is_empty());
        assert_eq!(d.push(b), vec![button("città", true)]);
    }

    #[test]
    fn what_is_not_a_message_is_skipped() {
        let mut d = Decoder::default();
        let stream = br#"garbage}}{"evt":"unknown"}{"evt":"btn","state":"on"}{"evt":"cmd","id":-1,"param":1}{"evt":"cmd","id":1.5,"param":1}{"evt":"beat","pos":1,"bpm":0}{not json}{"evt":"btn","name":"ok"}"#;
        // A button without a state is pressed.
        assert_eq!(d.push(stream), vec![button("ok", true)]);
    }

    #[test]
    fn an_endless_object_is_dropped_and_the_stream_goes_on() {
        let mut d = Decoder::default();
        let mut junk = br#"{"evt":"btn","name":""#.to_vec();
        junk.resize(MAX_MESSAGE + 10, b'x');
        assert!(d.push(&junk).is_empty());
        assert!(d.object.len() < MAX_MESSAGE);
        assert_eq!(
            d.push(br#"{"evt":"btn","name":"after","state":"on"}"#),
            vec![button("after", true)]
        );
    }

    /// What is left of a dropped object must not start another one, which
    /// would take in the messages after it.
    #[test]
    fn the_rest_of_a_dropped_object_takes_nothing_with_it() {
        let mut d = Decoder::default();
        let mut long = br#"{"evt":"btn","name":""#.to_vec();
        long.resize(MAX_MESSAGE + 10, b'x');
        long.extend_from_slice(br#"{","state":"on"}"#);
        assert!(d.push(&long).is_empty());
        assert_eq!(
            d.push(br#"{"evt":"btn","name":"strobe","state":"off"}"#),
            vec![button("strobe", false)]
        );
    }

    /// A dropped object that never ends is given up, also when the next
    /// messages do not start the usual way.
    #[test]
    fn a_dropped_object_is_not_skipped_for_ever() {
        let mut d = Decoder::default();
        let mut junk = br#"{"x":{"#.to_vec();
        junk.resize(MAX_MESSAGE + MAX_SKIPPED + 10, b'x');
        assert!(d.push(&junk).is_empty());
        assert_eq!(
            d.push(br#"{"name":"after","evt":"btn"}"#),
            vec![button("after", true)]
        );
    }

    #[test]
    fn numbers_and_flags_may_come_as_text() {
        assert_eq!(
            parse(br#"{"evt":"beat","change":"true","pos":"-3","bpm":"128.5"}"#),
            Some(Message::Beat {
                bpm: 128.5,
                pos: -3,
                change: true
            })
        );
    }

    #[test]
    fn a_command_parameter_is_a_percentage() {
        let value = |param| match (Message::Command { id: 3, param }).into_event() {
            Some(InputEvent::Os2lCmd { id: 3, value }) => value,
            other => {
                assert!(other.is_none(), "{other:?}");
                f32::NAN
            }
        };
        assert_eq!(value(0.0), 0.0);
        assert_eq!(value(50.0), 0.5);
        assert_eq!(value(100.0), 1.0);
        assert_eq!(value(250.0), 1.0);
        assert_eq!(value(-5.0), 0.0);
    }

    #[test]
    fn feedback_is_the_message_of_the_specification() {
        assert_eq!(
            feedback("program1", "", true),
            br#"{"evt":"feedback","name":"program1","state":"on"}"#
        );
        assert_eq!(
            feedback("a\"b", "fx", false),
            br#"{"evt":"feedback","name":"a\"b","page":"fx","state":"off"}"#
        );
    }
}
