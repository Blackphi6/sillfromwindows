//! Files between this PC and the Mac (0.7.0 kinds 34/49; iOSClient/DeviceFiles.swift,
//! Sources/StreamProtocol/FilePolicy.swift). The pure engines live in sill-proto; this
//! driver owns the disk: dropped files are read a part at a time (never whole), files
//! from the Mac are written to `Downloads › Sill` as `.part` and renamed only once
//! their SHA-256 has checked out, and an offer is asked about first unless this PC
//! asked for the files itself (Get Files) or Ask Before Receiving Files is off.
use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use sill_proto::files::{
    digest_b64url, file_reason, DropPoint, FileChunk, FileEntry, FileFlow, FileNames, FileOp,
    FileReceiver, FileSender, FileTransfer, ReceiveAction, SendAction,
};
use sill_proto::MessageKind;

use crate::model::FileChip;

/// FilePolicy.maxFiles / maxBytes.
pub const MAX_FILES: usize = 500;
pub const MAX_BYTES: u64 = 100_000_000_000;
/// How long a Get Files pick may wait for the Mac's panel (panelLimit + pickSlack).
const PICK_WAIT: Duration = Duration::from_secs(210);

pub type Outbound = Vec<(MessageKind, Vec<u8>)>;

fn transfer_msg(t: &FileTransfer) -> Option<(MessageKind, Vec<u8>)> {
    t.payload().map(|p| (MessageKind::FileTransfer, p))
}

/// "1 file", "3 files", with the first name when there is one (FilesCopy.what, trimmed).
pub fn what(names: &[String]) -> String {
    match names.len() {
        0 => "files".into(),
        1 => names[0].clone(),
        n => format!("{n} files"),
    }
}

/// A size in Finder units (FilesCopy.size).
pub fn size_text(bytes: u64) -> String {
    const UNITS: [(f64, &str); 4] = [(1e12, "TB"), (1e9, "GB"), (1e6, "MB"), (1e3, "KB")];
    for (scale, unit) in UNITS {
        if bytes as f64 >= scale {
            let v = bytes as f64 / scale;
            return if v >= 100.0 {
                format!("{v:.0} {unit}")
            } else {
                format!("{v:.1} {unit}")
            };
        }
    }
    format!("{bytes} bytes")
}

/// Why a transfer stopped, in words (FilesCopy's reason lines, PC wording).
pub fn reason_words(reason: &str, mac: &str) -> String {
    match reason {
        file_reason::OFF => format!("{mac} isn’t sharing files with devices."),
        file_reason::NOT_PAIRED => "Pair this PC with the Mac to send files.".into(),
        file_reason::LOCKED => format!("{mac} is locked. Unlock it, then try again."),
        file_reason::BUSY => "Another transfer is already running.".into(),
        file_reason::TOO_MANY => {
            format!("That’s more than {MAX_FILES} files. Send fewer at a time.")
        }
        file_reason::TOO_BIG => "That’s more than 100 GB. Send less at a time.".into(),
        file_reason::NO_ROOM => "There isn’t enough room for those files.".into(),
        file_reason::RATE => "Too many transfers at once. Wait a moment, then try again.".into(),
        file_reason::DECLINED => "The transfer was declined.".into(),
        file_reason::NO_ANSWER => "No answer came back. Try again.".into(),
        file_reason::STALLED => "The transfer stalled and was stopped.".into(),
        file_reason::DAMAGED => "The files arrived damaged and were not kept.".into(),
        file_reason::LOST => "The connection was lost during the transfer.".into(),
        file_reason::CANT_SAVE => "The files couldn’t be saved on this PC.".into(),
        file_reason::CANT_READ => "A file couldn’t be read on this PC.".into(),
        file_reason::NOTHING_CHOSEN => "Nothing was chosen on the Mac.".into(),
        file_reason::CANCELLED => "The transfer was cancelled.".into(),
        other => format!("The transfer stopped ({other})."),
    }
}

/// A cleaned name Windows will also take: reserved device names (CON, PRN, AUX, NUL,
/// COM1–9, LPT1–9, with any extension) gain a trailing underscore, and the characters
/// Windows forbids in a name become `-` (FileNames.clean already handled `/` and `:`).
pub fn windows_safe_name(name: &str) -> String {
    let cleaned: String = FileNames::clean(name)
        .chars()
        .map(|c| match c {
            '<' | '>' | '"' | '\\' | '|' | '?' | '*' => '-',
            c => c,
        })
        .collect();
    let stem = cleaned.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem[3..].chars().all(|c| ('1'..='9').contains(&c)));
    if reserved {
        format!("{cleaned}_")
    } else {
        cleaned
    }
}

/// Whether this session may send files / ask the Mac for files (FilePolicy.deviceOffers
/// / deviceGets, the parts this client can judge): the Mac's `files` word and a paired
/// session. `files` 1 takes, 2 also answers a pick.
pub fn can_send(host_files: Option<i64>, paired: Option<bool>) -> bool {
    host_files.unwrap_or(0) >= 1 && paired == Some(true)
}
pub fn can_pick(host_files: Option<i64>, paired: Option<bool>) -> bool {
    host_files.unwrap_or(0) >= 2 && paired == Some(true)
}

struct Outgoing {
    sender: FileSender,
    paths: Vec<PathBuf>,
    names: Vec<String>,
    hasher: Sha256,
    hashing_file: Option<u32>,
}

struct Incoming {
    receiver: FileReceiver,
    names: Vec<String>,
    planned: Vec<String>,
    dir: PathBuf,
    part: Option<(PathBuf, File)>,
    kept: Vec<String>,
    failed: bool,
}

struct Pending {
    transfer: u32,
    files: Vec<FileEntry>,
    names: Vec<String>,
    total: u64,
}

pub struct Files {
    next_transfer: u32,
    next_file: u32,
    out: Option<Outgoing>,
    inn: Option<Incoming>,
    pending: Option<Pending>,
    pick: Option<(u32, Instant)>,
    chip: Option<FileChip>,
    /// Where received files go; a test points it at a temp folder.
    save_dir: Option<PathBuf>,
}

impl Default for Files {
    fn default() -> Self {
        Files {
            next_transfer: 1,
            next_file: 1,
            out: None,
            inn: None,
            pending: None,
            pick: None,
            chip: None,
            save_dir: None,
        }
    }
}

impl Files {
    pub fn chip(&self) -> Option<FileChip> {
        self.chip.clone()
    }
    pub fn active(&self) -> bool {
        self.out.is_some() || self.inn.is_some() || self.pending.is_some() || self.pick.is_some()
    }
    /// A refusal this PC judges itself (the session may not send files).
    pub fn refused_chip(&mut self, title: String, reason: &str, mac: &str) {
        self.stopped_chip(title, reason, mac);
    }
    pub fn dismiss(&mut self) {
        if !self.active() {
            self.chip = None;
        }
    }
    fn alloc_transfer(&mut self) -> u32 {
        let id = self.next_transfer;
        self.next_transfer = self.next_transfer.wrapping_add(1).max(1);
        id
    }
    fn set_chip(&mut self, title: String, detail: String, progress: Option<f32>, asking: bool) {
        self.chip = Some(FileChip {
            title,
            detail,
            progress,
            asking,
            active: self.active(),
        });
    }
    fn stopped_chip(&mut self, title: String, reason: &str, mac: &str) {
        self.chip = Some(FileChip {
            title,
            detail: reason_words(reason, mac),
            progress: None,
            asking: false,
            active: false,
        });
    }

    /// Dropped (or picked) files go to the Mac. Directories and unreadable files are
    /// named in the chip and left out; nothing is read whole.
    pub fn send_files(
        &mut self,
        paths: Vec<PathBuf>,
        drop: Option<(f64, f64)>,
        mac: &str,
    ) -> Outbound {
        if self.out.is_some() {
            self.set_chip(
                "Already sending".into(),
                "Wait for this transfer, or cancel it first.".into(),
                self.chip.as_ref().and_then(|c| c.progress),
                false,
            );
            return Vec::new();
        }
        let mut entries = Vec::new();
        let mut kept_paths = Vec::new();
        let mut names = Vec::new();
        let mut skipped = 0usize;
        for path in paths {
            let meta = std::fs::metadata(&path);
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "File".into());
            match meta {
                Ok(m) if m.is_file() => {
                    let id = self.next_file;
                    self.next_file = self.next_file.wrapping_add(1).max(1);
                    entries.push(FileEntry {
                        id,
                        name: name.clone(),
                        size: m.len(),
                        type_: None,
                    });
                    kept_paths.push(path);
                    names.push(name);
                }
                _ => skipped += 1,
            }
        }
        if entries.is_empty() {
            self.stopped_chip("Nothing to send".into(), file_reason::CANT_READ, mac);
            return Vec::new();
        }
        if entries.len() > MAX_FILES {
            self.stopped_chip("Too many files".into(), file_reason::TOO_MANY, mac);
            return Vec::new();
        }
        let total: u64 = entries.iter().map(|e| e.size).sum();
        if total > MAX_BYTES {
            self.stopped_chip("Too much to send".into(), file_reason::TOO_BIG, mac);
            return Vec::new();
        }
        let transfer = self.alloc_transfer();
        // The engine holds no bytes: parts are read from disk as they go.
        let data = entries.iter().map(|_| Vec::new()).collect();
        let sender = FileSender::new(transfer, entries, data);
        let offer = sender.offer_at(drop.map(|(x, y)| DropPoint { x, y }));
        self.out = Some(Outgoing {
            sender,
            paths: kept_paths,
            names: names.clone(),
            hasher: Sha256::new(),
            hashing_file: None,
        });
        let mut detail = format!("Waiting for {mac}… ({})", size_text(total));
        if skipped > 0 {
            detail.push_str(&format!(" {skipped} item(s) couldn’t be sent."));
        }
        self.set_chip(
            format!("Sending {}", what(&names)),
            detail,
            Some(0.0),
            false,
        );
        transfer_msg(&offer).into_iter().collect()
    }

    /// Get Files: ask the Mac to show its Open panel (kind 49 `pick`).
    pub fn pick_files(&mut self, mac: &str) -> Outbound {
        if self.inn.is_some() || self.pending.is_some() || self.pick.is_some() {
            return Vec::new();
        }
        let transfer = self.alloc_transfer();
        self.pick = Some((transfer, Instant::now()));
        self.set_chip(
            format!("Get Files from {mac}"),
            format!("Choose files on {mac}…"),
            None,
            false,
        );
        transfer_msg(&FileTransfer::pick(transfer))
            .into_iter()
            .collect()
    }

    pub fn accept_incoming(&mut self, mac: &str) -> Outbound {
        let Some(p) = self.pending.take() else {
            return Vec::new();
        };
        self.begin_incoming(p, mac)
    }

    pub fn decline_incoming(&mut self, mac: &str) -> Outbound {
        let Some(p) = self.pending.take() else {
            return Vec::new();
        };
        self.stopped_chip(format!("Files from {mac}"), file_reason::DECLINED, mac);
        transfer_msg(&FileTransfer::refused(
            p.transfer,
            file_reason::DECLINED,
            None,
        ))
        .into_iter()
        .collect()
    }

    pub fn cancel(&mut self, mac: &str) -> Outbound {
        let mut out = Vec::new();
        if let Some(o) = self.out.as_mut() {
            if let Some(c) = o.sender.cancel(file_reason::CANCELLED) {
                out.extend(transfer_msg(&c));
            }
        }
        self.out = None;
        if let Some(inn) = self.inn.take() {
            out.extend(transfer_msg(&FileTransfer::cancel(
                inn.receiver.transfer,
                file_reason::CANCELLED,
                None,
            )));
            drop_part(inn);
        }
        if let Some(p) = self.pending.take() {
            out.extend(transfer_msg(&FileTransfer::refused(
                p.transfer,
                file_reason::DECLINED,
                None,
            )));
        }
        if let Some((transfer, _)) = self.pick.take() {
            out.extend(transfer_msg(&FileTransfer::cancel(
                transfer,
                file_reason::CANCELLED,
                None,
            )));
        }
        self.stopped_chip("Files".into(), file_reason::CANCELLED, mac);
        out
    }

    /// The session ended: transfers stop where they are, partial files go.
    pub fn session_ended(&mut self) {
        self.out = None;
        if let Some(inn) = self.inn.take() {
            drop_part(inn);
        }
        self.pending = None;
        self.pick = None;
        if self.chip.as_ref().is_some_and(|c| c.active) {
            self.chip = None;
        }
    }

    /// A pick nobody answered in time stops waiting (the Mac's panel limit + slack).
    pub fn tick(&mut self, mac: &str) {
        if let Some((_, at)) = self.pick {
            if at.elapsed() > PICK_WAIT {
                self.pick = None;
                self.stopped_chip(format!("Get Files from {mac}"), file_reason::NO_ANSWER, mac);
            }
        }
    }

    fn save_dir(&self) -> PathBuf {
        if let Some(d) = &self.save_dir {
            return d.clone();
        }
        dirs::download_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Sill")
    }

    fn begin_incoming(&mut self, p: Pending, mac: &str) -> Outbound {
        let dir = self.save_dir();
        if std::fs::create_dir_all(&dir).is_err() {
            self.stopped_chip(format!("Files from {mac}"), file_reason::CANT_SAVE, mac);
            return transfer_msg(&FileTransfer::refused(
                p.transfer,
                file_reason::CANT_SAVE,
                None,
            ))
            .into_iter()
            .collect();
        }
        let mut taken: HashSet<String> = HashSet::new();
        let planned: Vec<String> = p
            .files
            .iter()
            .map(|f| {
                let safe = windows_safe_name(&f.name);
                let unique =
                    FileNames::unique(&safe, |n| taken.contains(n) || dir.join(n).exists())
                        .unwrap_or(safe);
                taken.insert(unique.clone());
                unique
            })
            .collect();
        let total = p.total;
        let names = p.names.clone();
        self.inn = Some(Incoming {
            receiver: FileReceiver::new(p.transfer, p.files),
            names: names.clone(),
            planned,
            dir,
            part: None,
            kept: Vec::new(),
            failed: false,
        });
        self.set_chip(
            format!("Receiving {}", what(&names)),
            format!("From {mac} · {}", size_text(total)),
            Some(0.0),
            false,
        );
        transfer_msg(&FileTransfer::accepted(p.transfer))
            .into_iter()
            .collect()
    }

    /// A kind 49 from the Mac.
    pub fn on_transfer(
        &mut self,
        t: &FileTransfer,
        mac: &str,
        paired: Option<bool>,
        ask_before: bool,
    ) -> Outbound {
        match t.known_op() {
            Some(FileOp::Offer) => self.on_offer(t, mac, paired, ask_before),
            Some(FileOp::Answer) => {
                let Some(o) = self.out.as_mut() else {
                    return Vec::new();
                };
                match o.sender.answered(t) {
                    Some(SendAction::Stopped { reason, .. }) => {
                        let names = o.names.clone();
                        self.out = None;
                        self.stopped_chip(format!("Sending {}", what(&names)), &reason, mac);
                        Vec::new()
                    }
                    _ => self.pump_sender(mac),
                }
            }
            Some(FileOp::Ack) => {
                let Some(o) = self.out.as_mut() else {
                    return Vec::new();
                };
                if let Some(SendAction::Stopped { reason, .. }) = o.sender.acked(t) {
                    let names = o.names.clone();
                    self.out = None;
                    self.stopped_chip(format!("Sending {}", what(&names)), &reason, mac);
                    return Vec::new();
                }
                self.pump_sender(mac)
            }
            Some(FileOp::Done) => {
                if self
                    .out
                    .as_ref()
                    .is_some_and(|o| o.sender.transfer == t.transfer.unwrap_or(0))
                {
                    let o = self.out.take().unwrap();
                    let place = t.place.clone().unwrap_or_else(|| mac.to_string());
                    self.chip = Some(FileChip {
                        title: format!("Sent {}", what(&o.names)),
                        detail: format!("Kept on {mac} · {place}"),
                        progress: Some(1.0),
                        asking: false,
                        active: false,
                    });
                }
                Vec::new()
            }
            Some(FileOp::Cancel) => {
                let reason = t
                    .reason
                    .clone()
                    .unwrap_or_else(|| file_reason::CANCELLED.into());
                if self
                    .out
                    .as_ref()
                    .is_some_and(|o| Some(o.sender.transfer) == t.transfer)
                {
                    let o = self.out.take().unwrap();
                    self.stopped_chip(format!("Sending {}", what(&o.names)), &reason, mac);
                } else if self
                    .inn
                    .as_ref()
                    .is_some_and(|i| Some(i.receiver.transfer) == t.transfer)
                {
                    let inn = self.inn.take().unwrap();
                    let names = inn.names.clone();
                    drop_part(inn);
                    self.stopped_chip(format!("Receiving {}", what(&names)), &reason, mac);
                } else if self.pick.is_some_and(|(id, _)| Some(id) == t.transfer) {
                    self.pick = None;
                    self.stopped_chip(format!("Get Files from {mac}"), &reason, mac);
                } else if self
                    .pending
                    .as_ref()
                    .is_some_and(|p| Some(p.transfer) == t.transfer)
                {
                    self.pending = None;
                    self.stopped_chip(format!("Files from {mac}"), &reason, mac);
                }
                Vec::new()
            }
            Some(FileOp::End) => self.on_receive_actions(t, mac),
            _ => Vec::new(),
        }
    }

    fn on_offer(
        &mut self,
        t: &FileTransfer,
        mac: &str,
        paired: Option<bool>,
        ask_before: bool,
    ) -> Outbound {
        let Some(transfer) = t.transfer else {
            return Vec::new();
        };
        let files = t.files.clone().unwrap_or_default();
        let refuse = |reason: &str| {
            transfer_msg(&FileTransfer::refused(transfer, reason, None))
                .into_iter()
                .collect::<Outbound>()
        };
        if paired != Some(true) {
            return refuse(file_reason::NOT_PAIRED);
        }
        if self.inn.is_some() || self.pending.is_some() {
            return refuse(file_reason::BUSY);
        }
        if files.is_empty() || files.len() > MAX_FILES {
            return refuse(file_reason::TOO_MANY);
        }
        let total: u64 = files.iter().map(|f| f.size).sum();
        if total > MAX_BYTES {
            return refuse(file_reason::TOO_BIG);
        }
        let mut ids = HashSet::new();
        if files.iter().any(|f| !ids.insert(f.id)) {
            return refuse(file_reason::DAMAGED);
        }
        // Asked for by this PC's own Get Files, in time: taken at once
        // (FilePolicy.askedFor — the Mac's word alone never skips the question).
        let asked_for = t.asked == Some(true)
            && self
                .pick
                .is_some_and(|(id, at)| id == transfer && at.elapsed() <= PICK_WAIT);
        if asked_for {
            self.pick = None;
        }
        let names: Vec<String> = files.iter().map(|f| windows_safe_name(&f.name)).collect();
        let pending = Pending {
            transfer,
            files,
            names: names.clone(),
            total,
        };
        if asked_for || !ask_before {
            return self.begin_incoming(pending, mac);
        }
        self.pending = Some(pending);
        self.set_chip(
            format!("{mac} wants to send you {}", what(&names)),
            format!("{} · saved to Downloads › Sill", size_text(total)),
            None,
            true,
        );
        Vec::new()
    }

    /// A kind 34 part from the Mac.
    pub fn on_chunk(&mut self, payload: &[u8], mac: &str) -> Outbound {
        let Some(inn) = self.inn.as_mut() else {
            return Vec::new();
        };
        let actions = inn.receiver.chunk(payload);
        // Write what arrived to the current file's .part as it comes.
        let buffered = inn.receiver.take_buffered();
        if !buffered.is_empty() && !inn.failed {
            let idx = inn.kept.len();
            if inn.part.is_none() {
                let planned = inn
                    .planned
                    .get(idx)
                    .cloned()
                    .unwrap_or_else(|| "File".into());
                let part_path = inn.dir.join(format!("{planned}.part"));
                match File::create(&part_path) {
                    Ok(f) => inn.part = Some((part_path, f)),
                    Err(_) => inn.failed = true,
                }
            }
            if let Some((_, f)) = inn.part.as_mut() {
                if f.write_all(&buffered).is_err() {
                    inn.failed = true;
                }
            }
        }
        self.finish_receive_actions(actions, mac)
    }

    fn on_receive_actions(&mut self, t: &FileTransfer, mac: &str) -> Outbound {
        let Some(inn) = self.inn.as_mut() else {
            return Vec::new();
        };
        let actions = inn.receiver.peer_message(t, "Downloads › Sill");
        self.finish_receive_actions(actions, mac)
    }

    fn finish_receive_actions(&mut self, actions: Vec<ReceiveAction>, mac: &str) -> Outbound {
        let mut out = Vec::new();
        for action in actions {
            match action {
                ReceiveAction::Send(t) => out.extend(transfer_msg(&t)),
                ReceiveAction::FileKept { name: _, bytes } => {
                    let Some(inn) = self.inn.as_mut() else {
                        continue;
                    };
                    let idx = inn.kept.len();
                    let planned = inn
                        .planned
                        .get(idx)
                        .cloned()
                        .unwrap_or_else(|| "File".into());
                    // `bytes` holds only what was not drained to the .part already
                    // (nothing, in the usual flow; the whole file if a part was small
                    // enough to arrive with its end — either way it is appended).
                    let ok = write_kept(inn, &planned, &bytes);
                    if ok {
                        inn.kept.push(planned);
                    } else {
                        inn.failed = true;
                    }
                }
                ReceiveAction::Stopped { reason, .. } => {
                    if let Some(inn) = self.inn.take() {
                        let names = inn.names.clone();
                        drop_part(inn);
                        self.stopped_chip(format!("Receiving {}", what(&names)), &reason, mac);
                    }
                    return out;
                }
            }
        }
        // Progress / completion.
        if let Some(inn) = self.inn.as_ref() {
            let total = inn.receiver.total_bytes();
            let written = inn.receiver.written_bytes();
            if inn.receiver.is_over() {
                let inn = self.inn.take().unwrap();
                if inn.failed {
                    self.stopped_chip(
                        format!("Receiving {}", what(&inn.names)),
                        file_reason::CANT_SAVE,
                        mac,
                    );
                } else {
                    self.chip = Some(FileChip {
                        title: format!("Received {}", what(&inn.kept)),
                        detail: "Saved to Downloads › Sill".into(),
                        progress: Some(1.0),
                        asking: false,
                        active: false,
                    });
                }
            } else {
                let progress = if total == 0 {
                    1.0
                } else {
                    written as f32 / total as f32
                };
                let names = inn.names.clone();
                self.set_chip(
                    format!("Receiving {}", what(&names)),
                    format!(
                        "From {mac} · {} of {}",
                        size_text(written),
                        size_text(total)
                    ),
                    Some(progress),
                    false,
                );
            }
        }
        out
    }

    /// Send parts while the flow window allows (FileFlow: the shared window, since
    /// this client does not track away/active finely enough to claim the wide one).
    fn pump_sender(&mut self, mac: &str) -> Outbound {
        let mut out = Vec::new();
        while let Some(o) = self.out.as_mut() {
            let Some(action) = o.sender.next(FileFlow::SHARED) else {
                break;
            };
            match action {
                SendAction::SendPart {
                    file,
                    offset,
                    count,
                } => {
                    let Some(k) = o.sender.files().iter().position(|f| f.id == file) else {
                        break;
                    };
                    let total = o.sender.files()[k].size;
                    let path = o.paths[k].clone();
                    let mut buf = vec![0u8; count];
                    let read = File::open(&path).and_then(|mut f| {
                        f.seek(SeekFrom::Start(offset))?;
                        f.read_exact(&mut buf)
                    });
                    if read.is_err() {
                        let names = o.names.clone();
                        let cancel = o.sender.cancel(file_reason::CANT_READ);
                        self.out = None;
                        self.stopped_chip(
                            format!("Sending {}", what(&names)),
                            file_reason::CANT_READ,
                            mac,
                        );
                        out.extend(cancel.as_ref().and_then(transfer_msg));
                        return out;
                    }
                    if o.hashing_file != Some(file) {
                        o.hasher = Sha256::new();
                        o.hashing_file = Some(file);
                    }
                    o.hasher.update(&buf);
                    out.push((
                        MessageKind::FileChunk,
                        FileChunk::pack(file, "", total, offset, &buf),
                    ));
                }
                SendAction::SendEnd { file } => {
                    if o.hashing_file != Some(file) {
                        o.hasher = Sha256::new(); // a file of no bytes
                    }
                    let digest = o.hasher.clone().finalize();
                    let hash = digest_b64url(&digest);
                    o.hashing_file = None;
                    if let Some(end) = o.sender.end_message_with_hash(file, hash) {
                        out.extend(transfer_msg(&end));
                    }
                }
                SendAction::Stopped { reason, .. } => {
                    let names = o.names.clone();
                    self.out = None;
                    self.stopped_chip(format!("Sending {}", what(&names)), &reason, mac);
                    return out;
                }
            }
        }
        if let Some(o) = self.out.as_ref() {
            let total = o.sender.total_bytes();
            let acked = o.sender.acked_bytes();
            let progress = if total == 0 {
                1.0
            } else {
                acked as f32 / total as f32
            };
            let names = o.names.clone();
            self.set_chip(
                format!("Sending {}", what(&names)),
                format!("To {mac} · {} of {}", size_text(acked), size_text(total)),
                Some(progress),
                false,
            );
        }
        out
    }
}

fn drop_part(inn: Incoming) {
    if let Some((path, f)) = inn.part {
        drop(f);
        let _ = std::fs::remove_file(path);
    }
}

/// Finish one kept file: append any undrained bytes to its `.part`, then rename it
/// to its planned name (unique again if something landed there meanwhile).
fn write_kept(inn: &mut Incoming, planned: &str, rest: &[u8]) -> bool {
    if inn.part.is_none() {
        let part_path = inn.dir.join(format!("{planned}.part"));
        match File::create(&part_path) {
            Ok(f) => inn.part = Some((part_path, f)),
            Err(_) => return false,
        }
    }
    let (part_path, mut f) = inn.part.take().unwrap();
    if !rest.is_empty() && f.write_all(rest).is_err() {
        drop(f);
        let _ = std::fs::remove_file(&part_path);
        return false;
    }
    drop(f);
    let target = FileNames::unique(planned, |n| inn.dir.join(n).exists())
        .map(|n| inn.dir.join(n))
        .unwrap_or_else(|| inn.dir.join(planned));
    if std::fs::rename(&part_path, &target).is_err() {
        let _ = std::fs::remove_file(&part_path);
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sill-files-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn words_sizes_and_windows_names() {
        assert_eq!(what(&[]), "files");
        assert_eq!(what(&["a.txt".into()]), "a.txt");
        assert_eq!(what(&["a".into(), "b".into()]), "2 files");
        assert_eq!(size_text(500), "500 bytes");
        assert_eq!(size_text(1_500_000), "1.5 MB");
        assert_eq!(windows_safe_name("CON.txt"), "CON.txt_");
        assert_eq!(windows_safe_name("com1"), "com1_");
        assert_eq!(windows_safe_name("a<b>c.txt"), "a-b-c.txt");
        assert_eq!(windows_safe_name("../evil.txt"), "File..-evil.txt");
        assert!(can_send(Some(1), Some(true)));
        assert!(!can_send(Some(1), Some(false)));
        assert!(!can_pick(Some(1), Some(true)));
        assert!(can_pick(Some(2), Some(true)));
    }

    #[test]
    fn a_round_trip_through_two_drivers_saves_the_file() {
        let src = temp_dir("src");
        let dst = temp_dir("dst");
        let path = src.join("hello.bin");
        let data: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&path, &data).unwrap();

        let mut sender = Files::default();
        let mut receiver = Files {
            save_dir: Some(dst.clone()),
            ..Default::default()
        };

        let mut wire = sender.send_files(vec![path], None, "Mac");
        // Offer -> ask (ask-before on) -> accept -> parts/acks until done.
        let mut guard = 0;
        while !wire.is_empty() && guard < 10_000 {
            guard += 1;
            let mut next = Vec::new();
            for (kind, payload) in wire {
                match kind {
                    MessageKind::FileTransfer => {
                        let t = FileTransfer::parse(&payload).unwrap();
                        if t.known_op() == Some(FileOp::Offer) {
                            next.extend(receiver.on_transfer(&t, "Mac", Some(true), true));
                            assert!(receiver.chip().unwrap().asking);
                            next.extend(receiver.accept_incoming("Mac"));
                        } else if matches!(t.known_op(), Some(FileOp::Answer | FileOp::Ack)) {
                            next.extend(sender.on_transfer(&t, "Mac", Some(true), true));
                        } else if t.known_op() == Some(FileOp::End) {
                            next.extend(receiver.on_transfer(&t, "Mac", Some(true), true));
                        } else if t.known_op() == Some(FileOp::Done) {
                            next.extend(sender.on_transfer(&t, "Mac", Some(true), true));
                        }
                    }
                    MessageKind::FileChunk => {
                        next.extend(receiver.on_chunk(&payload, "Mac"));
                    }
                    _ => panic!("unexpected kind"),
                }
            }
            wire = next;
        }
        assert_eq!(std::fs::read(dst.join("hello.bin")).unwrap(), data);
        assert!(!dst.join("hello.bin.part").exists());
        assert!(receiver.chip().unwrap().title.starts_with("Received"));
        assert!(sender.chip().unwrap().title.starts_with("Sent"));
        let _ = std::fs::remove_dir_all(src);
        let _ = std::fs::remove_dir_all(dst);
    }

    #[test]
    fn an_unpaired_offer_is_refused_and_a_declined_one_says_so() {
        let mut f = Files::default();
        let offer = FileTransfer::offer(
            7,
            vec![FileEntry {
                id: 1,
                name: "a.txt".into(),
                size: 3,
                type_: None,
            }],
            None,
            None,
        );
        let out = f.on_transfer(&offer, "Mac", Some(false), true);
        let t = FileTransfer::parse(&out[0].1).unwrap();
        assert_eq!(t.accept, Some(false));
        assert_eq!(t.reason.as_deref(), Some(file_reason::NOT_PAIRED));

        f.on_transfer(&offer, "Mac", Some(true), true);
        let out = f.decline_incoming("Mac");
        let t = FileTransfer::parse(&out[0].1).unwrap();
        assert_eq!(t.reason.as_deref(), Some(file_reason::DECLINED));
    }
}
