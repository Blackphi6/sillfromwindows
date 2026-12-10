//! Files and photos between a device and the Mac (`Sources/StreamProtocol/Files.swift`
//! and `FilePolicy.swift`, 0.7.0; docs/files-plan.md §5): kind 34 carries a file's bytes
//! ([`FileChunk`]), kind 49 everything else ([`FileTransfer`]: the offer, the answer, the
//! acknowledgements that pace the sender, each file's SHA-256, the result, a cancel, a
//! device's pick). A device sends either only to a host whose window list says `files`
//! 1 or more, on a session whose kind 16 says `sessionPaired`; a host sends either only
//! to a device whose hello says `files`.
//!
//! The pure send/receive engines ([`FileSender`], [`FileReceiver`]) mirror the Swift
//! `FileSend`/`FileReceive` cores' wire-visible rules. Rate limits, answer timeouts and
//! the ask-before-receiving prompt are app/host policy, not wire rules; they live with
//! whoever drives these engines.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// One part of one file of an accepted transfer (kind 34, either way): pull request
/// #66's layout, byte for byte: the file's id (`u32` BE), its name (`u16` BE length,
/// then UTF-8), its whole size and this part's offset (`u64` BE each), then the bytes.
/// This protocol sends the name empty, since the offer named the file; a reader takes
/// a name it is given and ignores it.
pub struct FileChunk {
    pub id: u32,
    pub name: String,
    pub total: u64,
    pub offset: u64,
    pub bytes: Vec<u8>,
}

impl FileChunk {
    /// The most a receiver takes in one part (#66's): a larger part ends its transfer
    /// `damaged`. A sender of this protocol sends at most [`FileFlow::CHUNK_BYTES`].
    pub const MAX_BYTES: usize = 512 * 1024;
    /// The fixed bytes around the name: the id (4), the name's length (2), the size
    /// and the offset (8 each).
    pub const HEADER_BYTES: usize = 22;

    pub fn pack(id: u32, name: &str, total: u64, offset: u64, bytes: &[u8]) -> Vec<u8> {
        let n = &name.as_bytes()[..name.len().min(1024)];
        let mut d = Vec::with_capacity(Self::HEADER_BYTES + n.len() + bytes.len());
        d.extend_from_slice(&id.to_be_bytes());
        d.extend_from_slice(&(n.len() as u16).to_be_bytes());
        d.extend_from_slice(n);
        d.extend_from_slice(&total.to_be_bytes());
        d.extend_from_slice(&offset.to_be_bytes());
        d.extend_from_slice(bytes);
        d
    }

    pub fn unpack(d: &[u8]) -> Option<FileChunk> {
        if d.len() < 6 {
            return None;
        }
        let id = u32::from_be_bytes(d[0..4].try_into().ok()?);
        let n = u16::from_be_bytes(d[4..6].try_into().ok()?) as usize;
        if d.len() < 6 + n + 16 {
            return None;
        }
        let name = String::from_utf8(d[6..6 + n].to_vec()).ok()?;
        let total = u64::from_be_bytes(d[6 + n..14 + n].try_into().ok()?);
        let offset = u64::from_be_bytes(d[14 + n..22 + n].try_into().ok()?);
        Some(FileChunk {
            id,
            name,
            total,
            offset,
            bytes: d[22 + n..].to_vec(),
        })
    }
}

/// What a kind 49 does (`FileTransfer.op`). On the wire a String, never an enum: an op
/// a build does not know is ignored, so a later op never fails an older peer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileOp {
    Offer,
    Answer,
    Ack,
    End,
    Done,
    Cancel,
    Pick,
}

impl FileOp {
    pub fn as_str(self) -> &'static str {
        match self {
            FileOp::Offer => "offer",
            FileOp::Answer => "answer",
            FileOp::Ack => "ack",
            FileOp::End => "end",
            FileOp::Done => "done",
            FileOp::Cancel => "cancel",
            FileOp::Pick => "pick",
        }
    }

    pub fn from_wire(op: &str) -> Option<FileOp> {
        Some(match op {
            "offer" => FileOp::Offer,
            "answer" => FileOp::Answer,
            "ack" => FileOp::Ack,
            "end" => FileOp::End,
            "done" => FileOp::Done,
            "cancel" => FileOp::Cancel,
            "pick" => FileOp::Pick,
            _ => return None,
        })
    }
}

/// Why a transfer is refused or stopped (`FileTransfer.reason`). On the wire a
/// String: a reason a build does not know is shown by the message's own words.
pub mod file_reason {
    pub const OFF: &str = "off";
    pub const NOT_PAIRED: &str = "notPaired";
    pub const LOCKED: &str = "locked";
    pub const BUSY: &str = "busy";
    pub const TOO_MANY: &str = "tooMany";
    pub const TOO_BIG: &str = "tooBig";
    pub const NO_ROOM: &str = "noRoom";
    pub const RATE: &str = "rate";
    pub const DECLINED: &str = "declined";
    pub const NO_ANSWER: &str = "noAnswer";
    pub const STALLED: &str = "stalled";
    pub const DAMAGED: &str = "damaged";
    pub const LOST: &str = "lost";
    pub const CANT_SAVE: &str = "cantSave";
    pub const CANT_READ: &str = "cantRead";
    pub const NOTHING_CHOSEN: &str = "nothingChosen";
    pub const BACKGROUND: &str = "background";
    pub const CANCELLED: &str = "cancelled";
}

/// Kind 49, both ways: one JSON shape for every message of a transfer but its bytes.
/// `op` says which; every other field is optional and left out when nil.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FileTransfer {
    pub op: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transfer: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<FileEntry>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drop: Option<DropPoint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accept: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<u64>,
    /// base64url (unpadded) of the file's SHA-256.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "droppedInto"
    )]
    pub dropped_into: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "dropRefused"
    )]
    pub drop_refused: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// One file of an offer: its id (unique on the connection: kind 34's id), its name as
/// the sender has it (the receiver cleans it, [`FileNames`]), its exact size, and its
/// type identifier, which is informational only (never trusted).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    pub id: u32,
    pub name: String,
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "type")]
    pub type_: Option<String>,
}

/// Where a device's finger let go, as fractions of the picture: the files go into the
/// app under it. Absent: save, never drop.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DropPoint {
    pub x: f64,
    pub y: f64,
}

impl FileTransfer {
    /// The most a kind 49's JSON may be, either way.
    pub const MAX_PAYLOAD: usize = 512 * 1024;

    /// The op as this build knows it; None for one it does not (ignored).
    pub fn known_op(&self) -> Option<FileOp> {
        FileOp::from_wire(&self.op)
    }

    pub fn offer(
        transfer: u32,
        files: Vec<FileEntry>,
        drop: Option<DropPoint>,
        asked: Option<bool>,
    ) -> FileTransfer {
        FileTransfer {
            op: FileOp::Offer.as_str().into(),
            transfer: Some(transfer),
            files: Some(files),
            drop,
            asked,
            ..Default::default()
        }
    }

    pub fn accepted(transfer: u32) -> FileTransfer {
        FileTransfer {
            op: FileOp::Answer.as_str().into(),
            transfer: Some(transfer),
            accept: Some(true),
            ..Default::default()
        }
    }

    pub fn refused(transfer: u32, reason: &str, message: Option<String>) -> FileTransfer {
        FileTransfer {
            op: FileOp::Answer.as_str().into(),
            transfer: Some(transfer),
            accept: Some(false),
            reason: Some(reason.into()),
            message,
            ..Default::default()
        }
    }

    pub fn ack(transfer: u32, file: u32, offset: u64) -> FileTransfer {
        FileTransfer {
            op: FileOp::Ack.as_str().into(),
            transfer: Some(transfer),
            file: Some(file),
            offset: Some(offset),
            ..Default::default()
        }
    }

    pub fn end(transfer: u32, file: u32, sha256: String) -> FileTransfer {
        FileTransfer {
            op: FileOp::End.as_str().into(),
            transfer: Some(transfer),
            file: Some(file),
            sha256: Some(sha256),
            ..Default::default()
        }
    }

    pub fn done(transfer: u32, kept: Vec<String>, place: String) -> FileTransfer {
        FileTransfer {
            op: FileOp::Done.as_str().into(),
            transfer: Some(transfer),
            kept: Some(kept),
            place: Some(place),
            ..Default::default()
        }
    }

    pub fn cancel(transfer: u32, reason: &str, message: Option<String>) -> FileTransfer {
        FileTransfer {
            op: FileOp::Cancel.as_str().into(),
            transfer: Some(transfer),
            reason: Some(reason.into()),
            message,
            ..Default::default()
        }
    }

    pub fn pick(transfer: u32) -> FileTransfer {
        FileTransfer {
            op: FileOp::Pick.as_str().into(),
            transfer: Some(transfer),
            ..Default::default()
        }
    }

    /// Its JSON, or None when that would be more than `MAX_PAYLOAD` (never sent).
    pub fn payload(&self) -> Option<Vec<u8>> {
        let data = crate::wire::encode(self);
        if data.is_empty() || data.len() > Self::MAX_PAYLOAD {
            None
        } else {
            Some(data)
        }
    }

    /// A kind 49's JSON as received: None when it is more than `MAX_PAYLOAD` or not
    /// this shape.
    pub fn parse(payload: &[u8]) -> Option<FileTransfer> {
        if payload.len() > Self::MAX_PAYLOAD {
            return None;
        }
        crate::wire::decode(payload)
    }
}

/// How much of a file may be on its way at once (docs/files-plan.md §6.3): a sender
/// keeps at most a window of bytes beyond the receiver's last acknowledgement.
pub struct FileFlow;

impl FileFlow {
    /// The most a sender puts in one part.
    pub const CHUNK_BYTES: usize = 64 * 1024;
    /// At home while the person does nothing.
    pub const HOME_IDLE: usize = 512 * 1024;
    /// At home while the person uses the stream, or away while they do nothing.
    pub const SHARED: usize = 128 * 1024;
    /// Away while the person uses the stream, or while the link is behind or stalled.
    pub const TIGHT: usize = 64 * 1024;

    pub fn window(away: bool, active: bool, link_behind: bool) -> usize {
        if link_behind || (away && active) {
            Self::TIGHT
        } else if away || active {
            Self::SHARED
        } else {
            Self::HOME_IDLE
        }
    }

    /// Whether a part of `count` bytes may go, `in_flight` bytes being
    /// unacknowledged: within the window, or the first when nothing is.
    pub fn may_send(in_flight: u64, count: usize, window: usize) -> bool {
        in_flight == 0 || in_flight + (count as u64) <= (window as u64)
    }
}

/// File names as a receiver keeps them (`FileNames`, FilePolicy.swift): no path can
/// hide in a name, and no name is empty or a dotfile surprise.
pub struct FileNames;

impl FileNames {
    pub const MAX_BYTES: usize = 200;
    pub const FALLBACK: &'static str = "File";

    /// `clean(_:)`: NUL, `/` and `:` become `-`; control/format/line/paragraph
    /// separators are dropped; whitespace and trailing dots are trimmed at both
    /// ends (dots only at the end); a leading dot gains the fallback as a prefix;
    /// an empty result is the fallback; the result is cut to `MAX_BYTES` of UTF-8
    /// (on a scalar boundary, extension kept whole when it fits — see `cut` below).
    pub fn clean(name: &str) -> String {
        let mut s = String::new();
        for c in name.chars() {
            match c {
                '\0' | '/' | ':' => s.push('-'),
                c if is_dropped_category(c) => {}
                c => s.push(c),
            }
        }
        let mut t = trimmed(&s);
        if t.starts_with('.') {
            t = format!("{}{}", Self::FALLBACK, t);
        }
        if t.is_empty() {
            t = Self::FALLBACK.into();
        }
        let cut = Self::cut(&t);
        if cut.is_empty() {
            Self::FALLBACK.into()
        } else {
            cut
        }
    }

    /// Cut to at most `MAX_BYTES` of UTF-8 on a char boundary, keeping the extension
    /// (what follows the last dot, when it is 1..=16 bytes and the dot is not the
    /// first char) whole at the end.
    fn cut(name: &str) -> String {
        if name.len() <= Self::MAX_BYTES {
            return name.to_string();
        }
        let (base, ext) = split_name(name);
        if let Some(ext) = ext {
            let room = Self::MAX_BYTES - ext.len() - 1;
            let mut b = String::new();
            for c in base.chars() {
                if b.len() + c.len_utf8() > room {
                    break;
                }
                b.push(c);
            }
            return format!("{b}.{ext}");
        }
        let mut out = String::new();
        for c in name.chars() {
            if out.len() + c.len_utf8() > Self::MAX_BYTES {
                break;
            }
            out.push(c);
        }
        out
    }

    /// `unique(_:taken:)`: the name, or "base 2.ext", "base 3.ext", … until one is
    /// not taken; None after the Swift cap of tries.
    pub fn unique(name: &str, taken: impl Fn(&str) -> bool) -> Option<String> {
        if !taken(name) {
            return Some(name.to_string());
        }
        let (base, ext) = split_name(name);
        for n in 2..=(9_999 + 1) {
            let candidate = match &ext {
                Some(e) => format!("{base} {n}.{e}"),
                None => format!("{name} {n}"),
            };
            if !taken(&candidate) {
                return Some(candidate);
            }
        }
        None
    }
}

/// Split at the last dot when it is not the first char and the extension is
/// 1..=16 UTF-8 bytes (`split`, FilePolicy.swift).
fn split_name(name: &str) -> (&str, Option<&str>) {
    match name.rfind('.') {
        Some(i) if i > 0 => {
            let ext = &name[i + 1..];
            if !ext.is_empty() && ext.len() <= 16 {
                (&name[..i], Some(ext))
            } else {
                (name, None)
            }
        }
        _ => (name, None),
    }
}

/// Whitespace at both ends and dots at the end, until neither is left (`trimmed`).
fn trimmed(s: &str) -> String {
    let mut chars: Vec<char> = s.chars().collect();
    while chars.first().is_some_and(|c| c.is_whitespace()) {
        chars.remove(0);
    }
    while chars.last().is_some_and(|c| c.is_whitespace() || *c == '.') {
        chars.pop();
    }
    chars.into_iter().collect()
}

/// The Unicode general categories Swift drops in `clean`: control (Cc), format (Cf),
/// line separator (Zl), paragraph separator (Zp). Approximated with std predicates:
/// `char::is_control` is Cc; Cf/Zl/Zp are the listed scalar values.
fn is_dropped_category(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{00AD}' | '\u{0600}'..='\u{0605}' | '\u{061C}' | '\u{06DD}' | '\u{070F}'
            | '\u{0890}'..='\u{0891}' | '\u{08E2}' | '\u{180E}' | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206F}'
            | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}' | '\u{2028}' | '\u{2029}')
}

/// base64url (unpadded) of a SHA-256 digest, as `FileTransfer.sha256` carries it.
pub fn sha256_b64url(bytes: &[u8]) -> String {
    digest_b64url(&Sha256::digest(bytes))
}

/// base64url (unpadded) of a finished SHA-256 digest (a driver hashing a file as it
/// streams it hands its digest here).
pub fn digest_b64url(digest: &[u8]) -> String {
    const ALPHA: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in digest.chunks(3) {
        let b = [
            chunk[0] as u32,
            *chunk.get(1).unwrap_or(&0) as u32,
            *chunk.get(2).unwrap_or(&0) as u32,
        ];
        let n = (b[0] << 16) | (b[1] << 8) | b[2];
        out.push(ALPHA[(n >> 18) as usize & 63] as char);
        out.push(ALPHA[(n >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(ALPHA[(n >> 6) as usize & 63] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHA[n as usize & 63] as char);
        }
    }
    out
}

/// What driving a [`FileSender`] should do next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendAction {
    /// Send this kind 34 part (file id, offset, byte count — bytes come from the
    /// driver's own copy of the file).
    SendPart {
        file: u32,
        offset: u64,
        count: usize,
    },
    /// Send the kind 49 `end` for this file (its SHA-256 rides along).
    SendEnd { file: u32 },
    /// The transfer stopped; `by_peer` says the other end stopped it.
    Stopped { reason: String, by_peer: bool },
}

/// The sending half of one transfer (mirrors `FileSend`'s core): offer, wait for the
/// answer, then parts within the flow window as acks come back, an `end` per file,
/// and `done` from the receiver finishes it.
pub struct FileSender {
    pub transfer: u32,
    files: Vec<FileEntry>,
    data: Vec<Vec<u8>>,
    current: usize,
    sent_in_file: u64,
    sent_total: u64,
    acked_total: u64,
    starts: Vec<u64>,
    phase: SenderPhase,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SenderPhase {
    Offering,
    Sending,
    Finishing,
    Done,
    Cancelled,
}

impl FileSender {
    /// `files` are the offer's entries and `data` their bytes, in the same order.
    pub fn new(transfer: u32, files: Vec<FileEntry>, data: Vec<Vec<u8>>) -> FileSender {
        let mut starts = Vec::with_capacity(files.len());
        let mut at = 0u64;
        for f in &files {
            starts.push(at);
            at += f.size;
        }
        FileSender {
            transfer,
            files,
            data,
            current: 0,
            sent_in_file: 0,
            sent_total: 0,
            acked_total: 0,
            starts,
            phase: SenderPhase::Offering,
        }
    }

    pub fn offer(&self) -> FileTransfer {
        self.offer_at(None)
    }

    /// The offer, with where the files were dropped on the picture, if anywhere.
    pub fn offer_at(&self, drop: Option<DropPoint>) -> FileTransfer {
        FileTransfer::offer(self.transfer, self.files.clone(), drop, None)
    }

    pub fn files(&self) -> &[FileEntry] {
        &self.files
    }
    pub fn total_bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
    pub fn acked_bytes(&self) -> u64 {
        self.acked_total
    }
    pub fn sent_bytes(&self) -> u64 {
        self.sent_total
    }

    pub fn is_over(&self) -> bool {
        matches!(self.phase, SenderPhase::Done | SenderPhase::Cancelled)
    }

    /// Sent and not acknowledged.
    pub fn in_flight(&self) -> u64 {
        self.sent_total - self.acked_total
    }

    /// The receiver's answer: accepted, the sending starts (ask `next`); refused,
    /// stopped with its reason.
    pub fn answered(&mut self, t: &FileTransfer) -> Option<SendAction> {
        if self.phase != SenderPhase::Offering || t.transfer != Some(self.transfer) {
            return None;
        }
        if t.accept == Some(true) {
            self.phase = if self.files.is_empty() {
                SenderPhase::Finishing
            } else {
                SenderPhase::Sending
            };
            None
        } else {
            let why = t
                .reason
                .clone()
                .unwrap_or_else(|| file_reason::DECLINED.into());
            self.phase = SenderPhase::Cancelled;
            Some(SendAction::Stopped {
                reason: why,
                by_peer: true,
            })
        }
    }

    /// The next part within `window`, or the end of a file all of whose bytes went
    /// (a file of no bytes has only its end); None when the window is full or
    /// nothing is left to send.
    pub fn next(&mut self, window: usize) -> Option<SendAction> {
        if self.phase != SenderPhase::Sending || self.current >= self.files.len() {
            return None;
        }
        let f = &self.files[self.current];
        if self.sent_in_file < f.size {
            let count = ((FileFlow::CHUNK_BYTES as u64).min(f.size - self.sent_in_file)) as usize;
            if !FileFlow::may_send(self.in_flight(), count, window) {
                return None;
            }
            let action = SendAction::SendPart {
                file: f.id,
                offset: self.sent_in_file,
                count,
            };
            self.sent_in_file += count as u64;
            self.sent_total += count as u64;
            return Some(action);
        }
        let id = f.id;
        self.current += 1;
        self.sent_in_file = 0;
        if self.current == self.files.len() {
            self.phase = SenderPhase::Finishing;
        }
        Some(SendAction::SendEnd { file: id })
    }

    /// The bytes of a [`SendAction::SendPart`], packed as a kind 34 payload.
    pub fn part_payload(&self, action: &SendAction) -> Option<Vec<u8>> {
        let SendAction::SendPart {
            file,
            offset,
            count,
        } = action
        else {
            return None;
        };
        let k = self.files.iter().position(|f| f.id == *file)?;
        let data = &self.data[k];
        let start = *offset as usize;
        Some(FileChunk::pack(
            *file,
            "",
            self.files[k].size,
            *offset,
            &data[start..start + count],
        ))
    }

    /// The `end` message with a hash the driver computed while streaming the file
    /// from disk (so a large file is never held whole).
    pub fn end_message_with_hash(&self, file: u32, sha256: String) -> Option<FileTransfer> {
        self.files.iter().position(|f| f.id == file)?;
        Some(FileTransfer::end(self.transfer, file, sha256))
    }

    /// The `end` message for a file: its SHA-256 over the bytes the driver holds.
    pub fn end_message(&self, file: u32) -> Option<FileTransfer> {
        let k = self.files.iter().position(|f| f.id == file)?;
        Some(FileTransfer::end(
            self.transfer,
            file,
            sha256_b64url(&self.data[k]),
        ))
    }

    /// The receiver has written everything of `file` before `offset`. An ack of a
    /// file not sent, past what was sent, or going back ends the transfer `damaged`.
    pub fn acked(&mut self, t: &FileTransfer) -> Option<SendAction> {
        if !matches!(self.phase, SenderPhase::Sending | SenderPhase::Finishing)
            || t.transfer != Some(self.transfer)
        {
            return None;
        }
        let (file, offset) = (t.file?, t.offset?);
        let k = self.files.iter().position(|f| f.id == file)?;
        if offset > self.files[k].size {
            return self.stop(file_reason::DAMAGED);
        }
        let at = self.starts[k] + offset;
        if at < self.acked_total {
            return self.stop(file_reason::DAMAGED);
        }
        self.acked_total = at;
        None
    }

    /// A kind 49 from the receiver while sending: `done` finishes the transfer;
    /// `cancel` stops it.
    pub fn peer_message(&mut self, t: &FileTransfer) -> Option<SendAction> {
        if t.transfer != Some(self.transfer) {
            return None;
        }
        match t.known_op() {
            Some(FileOp::Done) if !self.is_over() => {
                self.phase = SenderPhase::Done;
                None
            }
            Some(FileOp::Cancel) if !self.is_over() => {
                let why = t
                    .reason
                    .clone()
                    .unwrap_or_else(|| file_reason::CANCELLED.into());
                self.phase = SenderPhase::Cancelled;
                Some(SendAction::Stopped {
                    reason: why,
                    by_peer: true,
                })
            }
            _ => None,
        }
    }

    /// This end stops the transfer; the driver sends the returned cancel.
    pub fn cancel(&mut self, reason: &str) -> Option<FileTransfer> {
        if self.is_over() {
            return None;
        }
        self.phase = SenderPhase::Cancelled;
        Some(FileTransfer::cancel(self.transfer, reason, None))
    }

    fn stop(&mut self, reason: &str) -> Option<SendAction> {
        self.phase = SenderPhase::Cancelled;
        Some(SendAction::Stopped {
            reason: reason.into(),
            by_peer: false,
        })
    }
}

/// What driving a [`FileReceiver`] should do next.
#[derive(Clone, Debug, PartialEq)]
pub enum ReceiveAction {
    /// Send this kind 49 (an answer, an ack, or `done`). Boxed: a FileTransfer is
    /// far larger than the other variants, and these actions are handled one by one.
    Send(Box<FileTransfer>),
    /// A file is complete and verified: its cleaned name and its bytes.
    FileKept { name: String, bytes: Vec<u8> },
    /// The transfer stopped; partial files are dropped, kept files stay.
    Stopped { reason: String, by_peer: bool },
}

/// The receiving half of one transfer (mirrors `FileReceive`'s core): parts must
/// arrive in order, file after file; each file is verified against the sender's
/// SHA-256 at its `end`; the driver writes kept files and reports where they went
/// through `finish_place`.
pub struct FileReceiver {
    pub transfer: u32,
    files: Vec<FileEntry>,
    current: usize,
    written_in_file: u64,
    written_total: u64,
    buffer: Vec<u8>,
    hasher: Sha256,
    kept: Vec<String>,
    over: bool,
}

impl FileReceiver {
    /// Start from an accepted offer (the driver has already decided to accept —
    /// policy such as pairing/space/rate lives with it).
    pub fn new(transfer: u32, files: Vec<FileEntry>) -> FileReceiver {
        FileReceiver {
            transfer,
            files,
            current: 0,
            written_in_file: 0,
            written_total: 0,
            buffer: Vec::new(),
            hasher: Sha256::new(),
            kept: Vec::new(),
            over: false,
        }
    }

    pub fn is_over(&self) -> bool {
        self.over
    }
    pub fn files(&self) -> &[FileEntry] {
        &self.files
    }
    pub fn total_bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
    pub fn written_bytes(&self) -> u64 {
        self.written_total
    }
    /// Bytes received for the current file so far, taken out so the driver can write
    /// them to disk as they arrive; the SHA-256 check at `end` still covers them
    /// (the hash is kept incrementally, not over this buffer).
    pub fn take_buffered(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.buffer)
    }

    /// A kind 34 part. Out-of-order parts, unknown files, parts past the file's
    /// size or over [`FileChunk::MAX_BYTES`] end the transfer `damaged`.
    pub fn chunk(&mut self, payload: &[u8]) -> Vec<ReceiveAction> {
        if self.over {
            return Vec::new();
        }
        let Some(part) = FileChunk::unpack(payload) else {
            return self.stop(file_reason::DAMAGED, false);
        };
        if part.bytes.len() > FileChunk::MAX_BYTES || self.current >= self.files.len() {
            return self.stop(file_reason::DAMAGED, false);
        }
        let f = &self.files[self.current];
        if part.id != f.id
            || part.total != f.size
            || part.offset != self.written_in_file
            || part.offset + part.bytes.len() as u64 > f.size
        {
            return self.stop(file_reason::DAMAGED, false);
        }
        self.hasher.update(&part.bytes);
        self.buffer.extend_from_slice(&part.bytes);
        self.written_in_file += part.bytes.len() as u64;
        self.written_total += part.bytes.len() as u64;
        vec![ReceiveAction::Send(Box::new(FileTransfer::ack(
            self.transfer,
            f.id,
            self.written_in_file,
        )))]
    }

    /// A kind 49 from the sender: `end` verifies and keeps the current file;
    /// `cancel` stops the transfer. `place` is where the driver writes files, in
    /// the receiver's words ("Downloads › Sill"), for the `done` message.
    pub fn peer_message(&mut self, t: &FileTransfer, place: &str) -> Vec<ReceiveAction> {
        if self.over || t.transfer != Some(self.transfer) {
            return Vec::new();
        }
        match t.known_op() {
            Some(FileOp::End) => {
                if self.current >= self.files.len() {
                    return self.stop(file_reason::DAMAGED, false);
                }
                let f = &self.files[self.current];
                if t.file != Some(f.id) || self.written_in_file != f.size {
                    return self.stop(file_reason::DAMAGED, false);
                }
                let Some(want) = &t.sha256 else {
                    return self.stop(file_reason::DAMAGED, false);
                };
                if *want != digest_b64url(&self.hasher.clone().finalize()) {
                    return self.stop(file_reason::DAMAGED, false);
                }
                let name = FileNames::clean(&f.name);
                let bytes = std::mem::take(&mut self.buffer);
                self.kept.push(name.clone());
                self.current += 1;
                self.written_in_file = 0;
                self.hasher = Sha256::new();
                let mut out = vec![ReceiveAction::FileKept { name, bytes }];
                if self.current == self.files.len() {
                    self.over = true;
                    out.push(ReceiveAction::Send(Box::new(FileTransfer::done(
                        self.transfer,
                        self.kept.clone(),
                        place.into(),
                    ))));
                }
                out
            }
            Some(FileOp::Cancel) => {
                let why = t
                    .reason
                    .clone()
                    .unwrap_or_else(|| file_reason::CANCELLED.into());
                self.over = true;
                vec![ReceiveAction::Stopped {
                    reason: why,
                    by_peer: true,
                }]
            }
            _ => Vec::new(),
        }
    }

    fn stop(&mut self, reason: &str, by_peer: bool) -> Vec<ReceiveAction> {
        self.over = true;
        vec![
            ReceiveAction::Send(Box::new(FileTransfer::cancel(self.transfer, reason, None))),
            ReceiveAction::Stopped {
                reason: reason.into(),
                by_peer,
            },
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: u32, name: &str, size: u64) -> FileEntry {
        FileEntry {
            id,
            name: name.into(),
            size,
            type_: None,
        }
    }

    #[test]
    fn chunk_pack_unpack_round_trip_and_layout() {
        let p = FileChunk::pack(0x01020304, "", 10, 4, b"hello");
        // id BE, name len 0, total BE, offset BE, bytes — #66's layout byte for byte.
        assert_eq!(&p[0..4], &[1, 2, 3, 4]);
        assert_eq!(&p[4..6], &[0, 0]);
        assert_eq!(&p[6..14], &10u64.to_be_bytes());
        assert_eq!(&p[14..22], &4u64.to_be_bytes());
        assert_eq!(&p[22..], b"hello");
        let u = FileChunk::unpack(&p).unwrap();
        assert_eq!((u.id, u.total, u.offset), (0x01020304, 10, 4));
        assert_eq!(u.bytes, b"hello");
        // A named chunk parses too; the name is carried, not used.
        let p2 = FileChunk::pack(7, "a.txt", 3, 0, b"abc");
        assert_eq!(FileChunk::unpack(&p2).unwrap().name, "a.txt");
        assert!(FileChunk::unpack(&p[..5]).is_none());
        assert!(FileChunk::unpack(&[]).is_none());
    }

    #[test]
    fn transfer_json_shapes_and_unknown_ops() {
        let offer = FileTransfer::offer(9, vec![entry(1, "a.png", 3)], None, None);
        let v: serde_json::Value = serde_json::from_slice(&offer.payload().unwrap()).unwrap();
        assert_eq!(v["op"], "offer");
        assert_eq!(v["transfer"], 9);
        assert_eq!(v["files"][0]["name"], "a.png");
        assert!(v.get("accept").is_none(), "nil fields are left out");
        let back = FileTransfer::parse(&offer.payload().unwrap()).unwrap();
        assert_eq!(back, offer);
        assert_eq!(back.known_op(), Some(FileOp::Offer));
        // An op from a later build parses and is simply not known.
        let future = FileTransfer {
            op: "teleport".into(),
            ..Default::default()
        };
        assert_eq!(future.known_op(), None);
        assert!(FileTransfer::parse(&vec![b'x'; FileTransfer::MAX_PAYLOAD + 1]).is_none());
    }

    #[test]
    fn sha256_b64url_is_unpadded_url_safe() {
        // SHA-256("") = e3b0c442... base64url unpadded:
        assert_eq!(
            sha256_b64url(b""),
            "47DEQpj8HBSa-_TImW-5JCeuQeRkm5NMpJWZG3hSuFU"
        );
        assert!(!sha256_b64url(b"abc").contains('='));
    }

    #[test]
    fn flow_window_rules() {
        assert_eq!(FileFlow::window(false, false, false), FileFlow::HOME_IDLE);
        assert_eq!(FileFlow::window(true, false, false), FileFlow::SHARED);
        assert_eq!(FileFlow::window(false, true, false), FileFlow::SHARED);
        assert_eq!(FileFlow::window(true, true, false), FileFlow::TIGHT);
        assert_eq!(FileFlow::window(false, false, true), FileFlow::TIGHT);
        assert!(FileFlow::may_send(0, 10_000, 1));
        assert!(FileFlow::may_send(100, 100, 200));
        assert!(!FileFlow::may_send(100, 101, 200));
    }

    #[test]
    fn name_cleaning() {
        assert_eq!(FileNames::clean("a/b:c.txt"), "a-b-c.txt");
        assert_eq!(FileNames::clean("  hello.txt  "), "hello.txt");
        assert_eq!(FileNames::clean("name..."), "name");
        assert_eq!(FileNames::clean(""), FileNames::FALLBACK);
        assert_eq!(FileNames::clean(".hidden"), "File.hidden");
        assert_eq!(FileNames::clean("a\0b"), "a-b");
        let long = format!("{}.txt", "x".repeat(300));
        let cleaned = FileNames::clean(&long);
        assert!(cleaned.len() <= FileNames::MAX_BYTES);
        assert!(cleaned.ends_with(".txt"));
        assert_eq!(
            FileNames::unique("a.txt", |n| n == "a.txt"),
            Some("a 2.txt".into())
        );
        assert_eq!(FileNames::unique("a.txt", |_| false), Some("a.txt".into()));
    }

    #[test]
    fn sender_receiver_full_round_trip() {
        let data = vec![b"hello world".to_vec(), Vec::new(), vec![7u8; 70_000]];
        let files: Vec<FileEntry> = data
            .iter()
            .enumerate()
            .map(|(i, d)| entry(10 + i as u32, &format!("f{i}.bin"), d.len() as u64))
            .collect();
        let mut sender = FileSender::new(42, files.clone(), data.clone());
        let mut receiver = FileReceiver::new(42, files);
        // Refused first: a refusal stops the sender with the peer's reason.
        let mut s2 = FileSender::new(43, vec![entry(1, "x", 1)], vec![vec![1]]);
        assert_eq!(
            s2.answered(&FileTransfer::refused(43, file_reason::DECLINED, None)),
            Some(SendAction::Stopped {
                reason: file_reason::DECLINED.into(),
                by_peer: true
            })
        );
        // Accept and drive both ends against each other.
        assert_eq!(sender.answered(&FileTransfer::accepted(42)), None);
        let mut kept: Vec<(String, Vec<u8>)> = Vec::new();
        let mut done_seen = false;
        while let Some(action) = sender.next(FileFlow::HOME_IDLE) {
            match action {
                SendAction::SendPart { .. } => {
                    let payload = sender.part_payload(&action).unwrap();
                    for a in receiver.chunk(&payload) {
                        match a {
                            ReceiveAction::Send(ack) => {
                                assert_eq!(sender.acked(&ack), None);
                            }
                            other => panic!("unexpected receiver action: {other:?}"),
                        }
                    }
                }
                SendAction::SendEnd { file } => {
                    let end = sender.end_message(file).unwrap();
                    for a in receiver.peer_message(&end, "Downloads › Sill") {
                        match a {
                            ReceiveAction::FileKept { name, bytes } => kept.push((name, bytes)),
                            ReceiveAction::Send(done) => {
                                assert_eq!(done.known_op(), Some(FileOp::Done));
                                assert_eq!(sender.peer_message(&done), None);
                                done_seen = true;
                            }
                            other => panic!("unexpected receiver action: {other:?}"),
                        }
                    }
                }
                SendAction::Stopped { .. } => panic!("sender stopped early"),
            }
        }
        assert!(sender.is_over());
        assert!(receiver.is_over());
        assert!(done_seen);
        assert_eq!(kept.len(), 3);
        for (i, (_, bytes)) in kept.iter().enumerate() {
            assert_eq!(bytes, &data[i], "file {i} bytes differ");
        }
        assert_eq!(kept[0].0, "f0.bin");
    }

    #[test]
    fn receiver_rejects_out_of_order_and_corrupt() {
        let files = vec![entry(1, "a.bin", 4)];
        // Wrong offset first.
        let mut r = FileReceiver::new(1, files.clone());
        let bad = FileChunk::pack(1, "", 4, 2, b"ab");
        let out = r.chunk(&bad);
        assert!(
            matches!(out.last(), Some(ReceiveAction::Stopped { reason, .. }) if reason == file_reason::DAMAGED)
        );
        assert!(r.is_over());
        // Right bytes, wrong hash at the end.
        let mut r2 = FileReceiver::new(1, files);
        let good = FileChunk::pack(1, "", 4, 0, b"abcd");
        assert_eq!(r2.chunk(&good).len(), 1);
        let end = FileTransfer::end(1, 1, sha256_b64url(b"XXXX"));
        let out = r2.peer_message(&end, "Downloads › Sill");
        assert!(
            matches!(out.last(), Some(ReceiveAction::Stopped { reason, .. }) if reason == file_reason::DAMAGED)
        );
    }
}
