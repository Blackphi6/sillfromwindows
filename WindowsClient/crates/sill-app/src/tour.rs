//! Take the Tour (W-36; iOSClient/TourPolicy.swift version 3's shape: one idea a
//! card, at most four rows, each row in the words of the screen it is about). The
//! Windows cards say what a mouse and keyboard do here instead of a finger: click,
//! right-click, drag, wheel, and Ctrl+wheel to zoom this PC's picture. A row about
//! what this Mac does not offer (Files, Menus, the Mac button) is left out.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub title: String,
    pub subtitle: Option<String>,
    pub rows: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Features {
    pub files: bool,
    pub menus: bool,
    pub gestures: bool,
}

/// This tour's version: a PC that has seen an older one is offered it once more.
pub const VERSION: i64 = 1;

pub fn steps(mac: &str, f: Features) -> Vec<Step> {
    let mac = if mac.is_empty() { "your Mac" } else { mac };
    let mut windows = vec![
        "Each window in the bar is a thumbnail: click one to stream it, right-click it to close, minimize or make it full screen.".into(),
        "Apps lists everything on the Mac; choosing an open app again shows its next window.".into(),
    ];
    if f.menus {
        windows.push("Menus has the menu bar of the app you’re using.".into());
    }
    windows.push(
        "Desktop shows the Mac’s whole screen; click it again for the next display. Aa sets a window’s text size."
            .into(),
    );
    let mut sharing = Vec::new();
    if f.files {
        sharing.push(
            "Drop files onto the picture to send them to the Mac. Files in the bar gets files back."
                .into(),
        );
    }
    sharing.push(
        "Share Clipboard keeps text copied here ready to paste on the Mac, and the other way round. Include Images adds pictures."
            .into(),
    );
    if f.gestures {
        sharing.push(
            "Mac has Mission Control, Spaces and the other trackpad gestures, as buttons.".into(),
        );
    }
    sharing.push("Ctrl does what Command does on the Mac, so Ctrl+C copies. Alt is Option.".into());
    vec![
        Step {
            title: "Click, Right-Click, Drag and Scroll".into(),
            subtitle: Some(format!("What you do here happens on {mac}.")),
            rows: vec![
                "Click to click, right-click for the Mac’s context menu.".into(),
                "Drag to move a window or select text, as on the Mac.".into(),
                "The mouse wheel scrolls. Reverse Scrolling is in Settings.".into(),
                "Ctrl+wheel zooms this PC’s picture in and out; the Mac’s screen does not change."
                    .into(),
            ],
        },
        Step {
            title: "Windows and Desktop".into(),
            subtitle: None,
            rows: windows,
        },
        Step {
            title: "Files, Clipboard and Keys".into(),
            subtitle: None,
            rows: sharing,
        },
        Step {
            title: "Settings".into(),
            subtitle: Some(format!("{mac}’s settings, then this PC’s.")),
            rows: vec![
                "Settings is the last button in the bar. Disconnect is at its bottom.".into(),
                "Pair This PC… there asks the Mac to show its pairing code.".into(),
                "Take the Tour there replays this tour.".into(),
            ],
        },
    ]
}

/// Where the tour is: a step, or over (done or skipped — both count as seen).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TourState {
    pub index: usize,
    pub total: usize,
}

impl TourState {
    pub fn new(total: usize) -> Option<TourState> {
        (total > 0).then_some(TourState { index: 0, total })
    }
    pub fn is_last(&self) -> bool {
        self.index + 1 >= self.total
    }
    /// Next, or None when the tour is over.
    pub fn next(mut self) -> Option<TourState> {
        if self.is_last() {
            None
        } else {
            self.index += 1;
            Some(self)
        }
    }
    pub fn back(mut self) -> TourState {
        self.index = self.index.saturating_sub(1);
        self
    }
    pub fn progress(&self) -> String {
        format!("Step {} of {}", self.index + 1, self.total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_are_short_and_rows_follow_the_mac() {
        let full = steps(
            "Mac mini",
            Features {
                files: true,
                menus: true,
                gestures: true,
            },
        );
        assert_eq!(full.len(), 4);
        assert!(full.iter().all(|s| s.rows.len() <= 4));
        assert!(full[0].rows.iter().any(|r| r.contains("Ctrl+wheel")));
        assert!(full[2].rows.iter().any(|r| r.contains("Drop files")));
        let bare = steps("", Features::default());
        assert!(!bare[1].rows.iter().any(|r| r.contains("Menus has")));
        assert!(!bare[2].rows.iter().any(|r| r.contains("Drop files")));
        assert!(bare[0].subtitle.as_ref().unwrap().contains("your Mac"));
    }

    #[test]
    fn walking_the_tour_ends_after_the_last_card() {
        let mut t = TourState::new(4).unwrap();
        assert_eq!(t.progress(), "Step 1 of 4");
        t = t.next().unwrap();
        t = t.back();
        assert_eq!(t.index, 0);
        for _ in 0..3 {
            t = t.next().unwrap();
        }
        assert!(t.is_last());
        assert!(t.next().is_none());
        assert!(TourState::new(0).is_none());
    }
}
