//! The contract between the app's parts. OWNER: the lead. Workers read it and build against it; a
//! change goes through the lead.
//!
//! Shape (Sill's own: a client object owns the connection, the views read its state):
//! - The UI thread (egui) reads [`Shared`] every frame and sends [`Command`]s.
//! - The controller thread (controller.rs) owns the session, the decoders and the stores; it
//!   applies commands, updates [`Shared`] and asks egui for a repaint.
//! - Decoded video goes through [`VideoSlot`], newest frame wins (latency beats quality).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use sill_proto::input::InputEvent;
use sill_proto::menu::MacMenu;
use sill_proto::settings::{HostSettingsChange, HostSettingsState};
use sill_proto::switcher::{AppInfo, StreamSource, WindowAction, WindowInfo};

/// What the UI asks for. Every control sends one of these; nothing else reaches the Mac.
/// (`WindowCommand` keeps the wire's name for kind 15.)
#[allow(clippy::enum_variant_names)]
#[derive(Debug, Clone)]
pub enum Command {
    /// Connect to a row of the connect screen (its [`MacRow::id`]).
    Connect(String),
    /// Connect to a saved Mac through its Remote Access addresses (the row's "Connect Remotely").
    ConnectRemotely(String),
    /// Pair with the code a Mac shows: `addr` is "host" or "host:port" (port 7455 when absent).
    PairWithCode {
        addr: String,
        code: String,
    },
    /// Pair with a `sill://pair…` link (pasted, or from the protocol handler).
    PairWithLink(String),
    /// Forget a saved Mac (its Mac ID).
    Forget(String),
    /// The connect screen's style: the switch beside the title, or a saved Mac's menu.
    SetConnectStyle(crate::connection_list::Style),
    /// Put a saved Mac in a group, or in none for `None` (the Group submenu).
    SetGroup {
        mac_id: String,
        group: Option<String>,
    },
    /// Delete a saved Mac's stored preview picture (its Mac ID).
    RemovePreview(String),
    /// End the session; back to the connect screen.
    Disconnect,
    /// Kind 6.
    Pick(StreamSource),
    /// Kind 7: a bundle ID from the app list.
    Launch(String),
    /// Kind 15.
    WindowCommand {
        window_id: u32,
        action: WindowAction,
    },
    /// Kind 8: one input event, positions already as fractions of the frame (0…1).
    Input(InputEvent),
    /// Kind 9: the stream panel's size in points and the Aa scale (None = Off).
    Viewport {
        width: f64,
        height: f64,
        scale: Option<f64>,
    },
    /// Kind 17 (through the settings ledger).
    ChangeSettings(HostSettingsChange),
    /// Kind 47: the Desktop button while the Desktop streams; the Mac's next display.
    NextDisplay,
    /// Kind 27 / 25: the Mac's menus.
    FetchMenu {
        id: String,
        title: String,
    },
    PressMenu {
        id: String,
        title: String,
    },
    /// Kind 28 by name ("swipeUp", "swipeDown", "swipeLeft", "swipeRight", "pinch", "spread").
    Gesture(String),
    /// Kinds 34/49: send these files to the Mac (dropped on the picture, with where
    /// they landed as fractions of it, when known).
    SendFiles {
        paths: Vec<std::path::PathBuf>,
        drop: Option<(f64, f64)>,
    },
    /// Kind 49 `pick`: ask the Mac to show its Open panel (Get Files).
    GetFiles,
    /// The incoming-files question's answers, and stopping any transfer.
    AcceptIncomingFiles,
    DeclineIncomingFiles,
    CancelFiles,
    DismissFiles,
    /// Pair This PC… over the stream: kind 21 asks the connected Mac to show its code.
    PairThisPc,
    /// The 12-digit code the Mac showed, typed in the pairing overlay.
    PairThisPcWithCode {
        code: String,
    },
    CancelPairThisPc,
    /// Check GitHub for a newer Windows release (W-43). Never downloads anything.
    CheckForUpdates,
    /// This device's own preferences (never sent): mute, share clipboard, reverse scrolling.
    SetPreference(Preference),
    /// The app is quitting: let every key and button go, say nothing more.
    Quit,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Preference {
    Mute(bool),
    ShareClipboard(bool),
    /// Clipboard generation 2's Include Images (off unless turned on).
    ClipboardImages(bool),
    /// Ask Before Receiving Files (on unless turned off).
    AskBeforeReceiving(bool),
    /// The tour version this PC has seen (tour::VERSION).
    TourSeen(i64),
    ReverseScrolling(bool),
    /// D2: false = Ctrl is ⌘ (default), true = the Windows key is ⌘.
    WindowsKeyIsCommand(bool),
}

/// Which screen shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Screen {
    #[default]
    Connect,
    /// Connected, or carried by a reconnect: the stream screen stays.
    Stream,
}

/// One row of the connect screen.
#[derive(Debug, Clone, PartialEq)]
pub struct MacRow {
    /// Stable within a run: "saved:<macID>" or "bonjour:<service name>".
    pub id: String,
    pub name: String,
    /// The trailing word: "Wi-Fi", "Wired", "Remote", "Not paired", "Update Sill", or none.
    pub word: Option<String>,
    /// A saved (paired) Mac's ID.
    pub mac_id: Option<String>,
    /// True while the row's dial or ask is under way (drawn lit).
    pub busy: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum PairingState {
    #[default]
    Idle,
    /// Dialing and proving; the words say what is happening.
    Working(String),
    /// The Mac answered "shown": its code is on its screen now. `address` is the host the ask
    /// reached, when the connect screen knows it: the card fills it in, so only the code is
    /// left to type (found live 2026-12-10: a discovered Mac's card asked for its address again).
    CodeShown {
        mac: String,
        address: Option<String>,
    },
    Paired {
        mac: String,
    },
    /// What failed and what to do, in Sill's words.
    Failed(String),
}

/// The connect screen's state.
#[derive(Debug, Clone, Default)]
pub struct ConnectModel {
    pub rows: Vec<MacRow>,
    /// Rows or tiles (ConnectionList.swift; tiles default, the choice persisted in prefs).
    pub style: crate::connection_list::Style,
    /// A saved Mac's group, by Mac ID (`Sill.macGroups` on iOS; `groups.json` here).
    pub groups: HashMap<String, String>,
    /// A saved Mac's stored last-frame picture, by Mac ID (tiles only).
    pub previews: HashMap<String, Picture>,
    /// The status line under the title ("Looking for Macs on this network", "Connecting to …").
    pub status: String,
    /// "Update Sill" notice, when a Mac's goodbye asked for it.
    pub notice: Option<String>,
    pub pairing: PairingState,
    /// True once discovery has run 3 s with nothing found (the hint shows).
    pub nothing_found: bool,
    /// Windows treats this network as Public (D4), when known.
    pub public_network: bool,
}

/// A thumbnail or an icon, decoded to RGBA once, with a counter that changes when it changes.
#[derive(Debug, Clone)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
    pub generation: u64,
}

/// The Mac's cursor shape (kind 14) and where the Mac's pointer is (kind 26).
#[derive(Debug, Clone, Default)]
pub struct MacCursor {
    pub shape: Option<Picture>,
    /// Hotspot and size in points.
    pub hotspot: (f32, f32),
    pub size: (f32, f32),
    /// Fractions of the frame while the Mac (not this PC) moves the pointer over it.
    pub mac_position: Option<(f64, f64)>,
}

/// The stream screen's state.
#[derive(Debug, Clone, Default)]
pub struct StreamModel {
    pub mac_name: String,
    pub host_version: Option<String>,
    pub windows: Vec<WindowInfo>,
    pub apps: Vec<AppInfo>,
    pub active: Option<StreamSource>,
    pub thumbnails: HashMap<u32, Picture>,
    pub icons: HashMap<String, Picture>,
    pub settings: Option<HostSettingsState>,
    /// The settings ledger's view: what the controls show (the Mac's state with this PC's
    /// unanswered picks over it), and the last refusal's words.
    pub settings_shown: Option<HostSettingsState>,
    pub settings_problem: Option<String>,
    pub menus: Option<MacMenu>,
    /// Answers to menu fetches, by menu id.
    pub menu_items: HashMap<String, MacMenu>,
    pub cursor: MacCursor,
    /// The Mac is locked or another user is on it: LockedMac.line's words, for the Apps drawer and
    /// the Settings panel's header (Switcher.swift:131). Never drawn over the picture.
    pub locked: Option<String>,
    /// What covers the picture (LockedMac.shade, Switcher.swift:106-160): only while another user is
    /// on the Mac, then "Unlocking…" until the next keyframe (at most 4 s). A Mac whose own screen is
    /// locked has NO cover: its lock screen streams, so the person can type the password.
    pub cover: Option<Cover>,
    /// The link's line over the stream ("The link can't keep up with Pro. Lower it in Settings.").
    pub link_line: Option<String>,
    /// "Reconnecting to …" while the session is carried by a reconnect.
    pub reconnecting: Option<String>,
    /// The Mac shares its clipboard (WindowList.clipboard >= 1).
    pub mac_clipboard: bool,
    /// The Mac takes clipboard images too (WindowList.clipboard >= 2).
    pub mac_clipboard_images: bool,
    /// The Mac's files word (WindowList.files): 1 takes files, 2 also answers Get Files.
    pub mac_files: Option<i64>,
    /// This session is paired (kind 16 sessionPaired); files need it.
    pub session_paired: Option<bool>,
    /// The files chip over the picture, while a transfer runs or just ended.
    pub files_chip: Option<FileChip>,
    /// The Pair This PC overlay's state (kind 21 + the typed code).
    pub pairing: PairingState,
    /// The update check's line, and the release page to open when one is newer.
    pub update_line: Option<String>,
    pub update_url: Option<String>,
    /// The Mac repeats held keys (WindowList.keyRepeat >= 1): send characters as keys.
    pub mac_key_repeat: bool,
    /// The Mac takes trackpad gestures (WindowList.gestures >= 1).
    pub mac_gestures: bool,
    /// DesktopDisplays: the Desktop's stops, the one shown (from 1), and their names.
    pub desktop_displays: Option<i64>,
    pub desktop_display: Option<i64>,
    pub desktop_display_names: Vec<String>,
    /// Diagnostics: decoded frames a second and the round trip in ms (no frame age: the Mac's
    /// clock is not this PC's).
    pub fps: f64,
    pub rtt_ms: f64,
}

/// A cover over the stream: LockedMac.title and LockedMac.detail.
#[derive(Debug, Clone, PartialEq)]
pub struct Cover {
    pub title: String,
    pub detail: Option<String>,
}

/// The files chip (FileChip.swift): what is moving, how far, and whether it asks.
#[derive(Debug, Clone, PartialEq)]
pub struct FileChip {
    pub title: String,
    pub detail: String,
    pub progress: Option<f32>,
    pub asking: bool,
    pub active: bool,
}

/// This PC's own preferences, persisted by the controller.
#[derive(Debug, Clone, PartialEq)]
pub struct Preferences {
    pub mute: bool,
    pub share_clipboard: bool,
    pub clipboard_images: bool,
    pub ask_before_receiving: bool,
    pub tour_version: i64,
    pub reverse_scrolling: bool,
    pub windows_key_is_command: bool,
    /// The connect screen's style (ConnectionList.swift `Sill.connectionStyle`; tiles default).
    pub connect_style: crate::connection_list::Style,
}

impl Default for Preferences {
    fn default() -> Self {
        Preferences {
            mute: false,
            share_clipboard: true,
            clipboard_images: false,
            ask_before_receiving: true,
            tour_version: 0,
            reverse_scrolling: false,
            windows_key_is_command: false,
            connect_style: crate::connection_list::Style::Tiles,
        }
    }
}

/// Everything the UI draws, behind one lock. The controller writes, the UI reads (clone what you
/// keep across frames; hold the lock briefly).
#[derive(Debug, Clone, Default)]
pub struct AppModel {
    pub screen: Screen,
    pub connect: ConnectModel,
    pub stream: StreamModel,
    pub prefs: Preferences,
    /// This PC's name as the Mac sees it ("‹PC name› (Windows)", D8).
    pub device_name: String,
}

pub type Shared = Arc<Mutex<AppModel>>;

/// One decoded video frame: BGRA8, `stride` bytes a row.
#[derive(Debug)]
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub bgra: Vec<u8>,
    /// Counts up; the UI uploads only a frame it has not shown.
    pub serial: u64,
}

/// Newest decoded frame; the decoder replaces, the UI takes.
pub type VideoSlot = Arc<Mutex<Option<VideoFrame>>>;

/// How the controller wakes the UI (egui's `Context::request_repaint`, or nothing in tests).
pub type Waker = Arc<dyn Fn() + Send + Sync>;
