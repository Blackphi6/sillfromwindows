//! Small JSON kinds: `MacPointer` (Pointer.swift, kind 26), `TrackpadGesture` (Gesture.swift,
//! kind 28), `Clipboard` (Clipboard.swift, kind 32).

use crate::wire;
use serde::{Deserialize, Serialize};

/// `MacPointer` (Pointer.swift:17-43), kind 26: where the Mac's pointer is in the streamed frame.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MacPointer {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inside: Option<bool>,
    /// The kind 8 messages the host had read on this connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<i64>,
}

impl MacPointer {
    /// `rounded`: four decimals.
    pub fn rounded(v: f64) -> f64 {
        (v * 10_000.0).round() / 10_000.0
    }

    /// `position`: only when inside and both coordinates are finite.
    pub fn position(&self) -> Option<(f64, f64)> {
        if self.inside != Some(true) {
            return None;
        }
        match (self.x, self.y) {
            (Some(x), Some(y)) if x.is_finite() && y.is_finite() => Some((x, y)),
            _ => None,
        }
    }
}

/// `TrackpadGesture` (Gesture.swift:13-39), kind 28. The name is a string (a later host may send
/// more); only to a host whose window list says `gestures` 1 or more.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackpadGesture {
    pub gesture: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingers: Option<i64>,
}

impl TrackpadGesture {
    pub const SWIPE_UP: &'static str = "swipeUp";
    pub const SWIPE_DOWN: &'static str = "swipeDown";
    pub const SWIPE_LEFT: &'static str = "swipeLeft";
    pub const SWIPE_RIGHT: &'static str = "swipeRight";
    pub const PINCH: &'static str = "pinch";
    pub const SPREAD: &'static str = "spread";
    pub const NAMES: [&'static str; 6] = [
        "swipeUp",
        "swipeDown",
        "swipeLeft",
        "swipeRight",
        "pinch",
        "spread",
    ];
    pub const GENERATION: i64 = 1;
}

/// `Clipboard` (Clipboard.swift), kind 32. Generation 1 is text; generation 2 (0.7.0)
/// adds `image` between peers that both said so (`accepts` 2 and a host list saying
/// `clipboard` 2). This client sends generation 2 only while its Include Images switch is on (off by default).
/// A device's `stop` ends its subscription.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clipboard {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "wire::b64_opt"
    )]
    pub image: Option<Vec<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<bool>,
    /// On a subscription (0.7.0, generation 2): the generation this device takes —
    /// 2 for images too (its Include Images on). Left out of a subscription, the host
    /// sends text alone; left out of a Paste, what it said before stands. This client
    /// sends it only while Include Images is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepts: Option<i64>,
}

impl Clipboard {
    /// Text is at most 256 KB of UTF-8 (Clipboard.swift).
    pub const MAX_TEXT_BYTES: usize = 256 * 1024;
    /// The most image either way (0.7.0): 8 MiB of PNG or JPEG; a bigger copy is
    /// re-encoded to fit before it is sent.
    pub const MAX_IMAGE_BYTES: usize = 8 << 20;

    /// `imageType(_:)`: "public.png" or "public.jpeg" by the image's first bytes,
    /// else None — what either side takes.
    pub fn image_type(data: &[u8]) -> Option<&'static str> {
        if data.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
            Some("public.png")
        } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some("public.jpeg")
        } else {
            None
        }
    }
}
