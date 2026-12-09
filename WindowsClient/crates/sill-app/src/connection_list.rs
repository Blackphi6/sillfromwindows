//! The connect screen's arrangement (rows, or tiles with each saved Mac's last picture), the
//! groups a saved Mac can be put in, and the stored pictures — pure rules, no egui, no disk.
//! OWNER: worker U1. The oracle is `iOSClient/ConnectionList.swift` (issue #116); the checks in
//! `Tests/checks/connection-list/main.swift` are mirrored in the tests below. Where Windows
//! differs it is said here, not silently: there is one window, so `takes_preview` has no
//! scene-active condition, and Disconnect does not ask the Mac for a fresh keyframe first (no
//! `freshPicture` wait) — the preview is the last decoded frame at the session's end. One rule is
//! not ported at all: `carryingGroup` (a retired saved record's group moving to its successor),
//! because this client has no superseding path — a re-pairing replaces the record under the same
//! Mac ID (controller.rs `paired`) — so there is nothing to carry it to yet.

use std::collections::{HashMap, HashSet};

/// Rows or tiles on the connect screen. Stored under `Sill.connectionStyle` on iOS; on Windows
/// under `connectionStyle` in `prefs.json` (store.rs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Style {
    List,
    #[default]
    Tiles,
}

impl Style {
    pub fn toggled(self) -> Style {
        match self {
            Style::List => Style::Tiles,
            Style::Tiles => Style::List,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Style::List => "list",
            Style::Tiles => "tiles",
        }
    }

    /// The style to show: the stored choice, "list" or "tiles", else the default (nil, nothing
    /// stored, or a value no build writes).
    pub fn stored(raw: Option<&str>) -> Style {
        match raw {
            Some("list") => Style::List,
            Some("tiles") => Style::Tiles,
            _ => Style::Tiles,
        }
    }
}

/// The brightest a colour channel may be in a picture that counts as black
/// (ConnectionList.swift `blackLevel`).
pub const BLACK_LEVEL: u8 = 24;
/// The groups offered before any is made.
pub const PRESET_GROUPS: [&str; 3] = ["Home", "Work", "Personal"];
/// The section of the Macs with no group, once any Mac has one. Never a group's own name.
pub const OTHER_TITLE: &str = "Other";
pub const MAX_GROUP_LENGTH: usize = 32;
/// Two tile columns at this width and wider.
pub const TWO_COLUMN_MIN_WIDTH: f32 = 340.0;
/// The tile picture's width at most, in points, and its scale: 640 pixels at most.
pub const PREVIEW_POINTS: f64 = 320.0;
pub const PREVIEW_SCALE: f64 = 2.0;

/// Cleans a group name: whitespace and newlines collapsed to single spaces, at most
/// `MAX_GROUP_LENGTH` characters; a preset's name in any case is the preset; nil when blank or
/// Other in any case (where the Macs with no group already are).
pub fn clean_group(raw: Option<&str>) -> Option<String> {
    let raw = raw?;
    let words: Vec<&str> = raw.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    let joined = words.join(" ");
    let mut name: String = joined.chars().take(MAX_GROUP_LENGTH).collect();
    name = name.trim_end().to_string();
    if name.is_empty() || name.eq_ignore_ascii_case(OTHER_TITLE) {
        return None;
    }
    for preset in PRESET_GROUPS {
        if preset.eq_ignore_ascii_case(&name) {
            return Some(preset.to_string());
        }
    }
    Some(name)
}

/// Reads the stored groups (a JSON object of Mac ID to group name); a value that does not clean
/// is dropped, as is an empty or oversized key.
pub fn decode_groups(text: Option<&str>) -> HashMap<String, String> {
    let Some(text) = text else {
        return HashMap::new();
    };
    let Ok(raw) = serde_json::from_str::<HashMap<String, String>>(text) else {
        return HashMap::new();
    };
    let mut out = HashMap::new();
    for (mac_id, group) in raw {
        if !mac_id.is_empty() && mac_id.len() <= 128 {
            if let Some(clean) = clean_group(Some(&group)) {
                out.insert(mac_id, clean);
            }
        }
    }
    out
}

/// Writes the groups back, keys sorted, so the file does not churn.
pub fn encode_groups(groups: &HashMap<String, String>) -> String {
    let mut keys: Vec<&String> = groups.keys().collect();
    keys.sort();
    let mut parts = Vec::with_capacity(groups.len());
    for k in keys {
        parts.push(format!(
            "{}:{}",
            serde_json::to_string(k).unwrap_or_default(),
            serde_json::to_string(&groups[k]).unwrap_or_default()
        ));
    }
    format!("{{{}}}", parts.join(","))
}

/// Puts `mac_id` in `group`, or in none for nil, blank or Other. A name already in use in
/// another case ("home office" beside "Home Office") is that group, so one name never makes two
/// sections.
pub fn setting_group(
    group: Option<&str>,
    mac_id: &str,
    groups: &HashMap<String, String>,
) -> HashMap<String, String> {
    if mac_id.is_empty() || mac_id.len() > 128 {
        return groups.clone();
    }
    let mut next = groups.clone();
    if let Some(clean) = clean_group(group) {
        let existing = groups
            .values()
            .filter(|g| g.eq_ignore_ascii_case(&clean))
            .min()
            .cloned();
        next.insert(mac_id.to_string(), existing.unwrap_or(clean));
    } else {
        next.remove(mac_id);
    }
    next
}

/// Compares as Finder sorts: case-insensitive, digit runs by value ("Room 9" before "Room 10").
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (mut ai, mut bi) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (ai.peek(), bi.peek()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(&ac), Some(&bc)) => {
                if ac.is_ascii_digit() && bc.is_ascii_digit() {
                    let an: String =
                        std::iter::from_fn(|| ai.next_if(|c| c.is_ascii_digit())).collect();
                    let bn: String =
                        std::iter::from_fn(|| bi.next_if(|c| c.is_ascii_digit())).collect();
                    let an = an.trim_start_matches('0');
                    let bn = bn.trim_start_matches('0');
                    let ord = an.len().cmp(&bn.len()).then_with(|| an.cmp(bn));
                    if ord != Ordering::Equal {
                        return ord;
                    }
                } else {
                    let ord = ac.to_ascii_lowercase().cmp(&bc.to_ascii_lowercase());
                    if ord != Ordering::Equal {
                        return ord;
                    }
                    ai.next();
                    bi.next();
                }
            }
        }
    }
}

/// The order groups come in, in the Group menu and as sections, whatever order the Macs are
/// listed in: the presets in their order, then other names as Finder sorts them.
pub fn ordered(names: &HashSet<String>) -> Vec<String> {
    let mut out: Vec<String> = PRESET_GROUPS
        .iter()
        .filter(|p| names.contains(**p))
        .map(|p| p.to_string())
        .collect();
    let mut rest: Vec<String> = names
        .iter()
        .filter(|n| !PRESET_GROUPS.contains(&n.as_str()))
        .cloned()
        .collect();
    rest.sort_by(|a, b| natural_cmp(a, b));
    out.append(&mut rest);
    out
}

/// The Group menu's names: every preset, then the other names in use.
pub fn available_groups(groups: &HashMap<String, String>) -> Vec<String> {
    let mut names: HashSet<String> = PRESET_GROUPS.iter().map(|s| s.to_string()).collect();
    for g in groups.values() {
        if let Some(clean) = clean_group(Some(g)) {
            names.insert(clean);
        }
    }
    ordered(&names)
}

/// One group of rows on the connect screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section<T> {
    /// None for the single flat section when no row has a group.
    pub title: Option<String>,
    pub items: Vec<T>,
}

/// Groups `items` by each item's Mac ID in `groups`: the groups in `ordered`'s order, each
/// keeping the items' own order, then Other for the rest. When no item has a group, a single
/// section with `title: None`, so the connect screen has no header and is the flat list it
/// always was.
pub fn sections<T: Clone>(
    items: &[T],
    mac_id: impl Fn(&T) -> Option<String>,
    groups: &HashMap<String, String>,
) -> Vec<Section<T>> {
    if items.is_empty() {
        return Vec::new();
    }
    let mut by_group: HashMap<String, Vec<T>> = HashMap::new();
    let mut ungrouped: Vec<T> = Vec::new();
    for item in items {
        match mac_id(item)
            .as_deref()
            .and_then(|id| groups.get(id))
            .and_then(|g| clean_group(Some(g)))
        {
            Some(g) => by_group.entry(g).or_default().push(item.clone()),
            None => ungrouped.push(item.clone()),
        }
    }
    if by_group.is_empty() {
        return vec![Section {
            title: None,
            items: items.to_vec(),
        }];
    }
    let names: HashSet<String> = by_group.keys().cloned().collect();
    let mut out: Vec<Section<T>> = ordered(&names)
        .into_iter()
        .filter_map(|name| {
            by_group.remove(&name).map(|items| Section {
                title: Some(name),
                items,
            })
        })
        .collect();
    if !ungrouped.is_empty() {
        out.push(Section {
            title: Some(OTHER_TITLE.to_string()),
            items: ungrouped,
        });
    }
    out
}

/// Safe filename for a saved Mac's preview JPEG (`<macID>.jpg`); nil for anything that could
/// traverse paths or is not a valid identifier.
pub fn preview_file_name(mac_id: &str) -> Option<String> {
    if mac_id.is_empty()
        || mac_id.len() > 128
        || !mac_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return None;
    }
    Some(format!("{mac_id}.jpg"))
}

/// `.jpg` filenames in the preview folder whose Mac ID is no longer in `keeping_mac_ids`.
pub fn stale_preview_files(files: &[String], keeping_mac_ids: &HashSet<String>) -> Vec<String> {
    files
        .iter()
        .filter(|f| f.ends_with(".jpg") && !keeping_mac_ids.contains(&f[..f.len() - 4]))
        .cloned()
        .collect()
}

/// What a launch or a change of style does to the tiles' pictures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewPlan {
    /// File names to delete: only those of Macs no longer saved.
    pub delete: Vec<String>,
    /// The saved Macs whose kept picture shows, in order.
    pub show: Vec<String>,
}

/// A style never deletes a picture (switched to the list and back, the thumbnail comes back).
/// With tiles every saved Mac with a file shows its picture; with the list none shows, and
/// every file stays for when tiles come back. Either way the files of Macs no longer saved go.
pub fn preview_plan(
    style: Style,
    files: &[String],
    saved_mac_ids: &HashSet<String>,
) -> PreviewPlan {
    let delete = stale_preview_files(files, saved_mac_ids);
    if style != Style::Tiles {
        return PreviewPlan {
            delete,
            show: Vec::new(),
        };
    }
    let mut show: Vec<String> = files
        .iter()
        .filter(|f| {
            f.ends_with(".jpg")
                && saved_mac_ids.contains(&f[..f.len() - 4])
                && preview_file_name(&f[..f.len() - 4]).as_deref() == Some(f.as_str())
        })
        .map(|f| f[..f.len() - 4].to_string())
        .collect();
    show.sort();
    PreviewPlan { delete, show }
}

/// Whether a session's end keeps a picture of the Mac's screen for its tile. Only while tiles
/// are on, the default: a Mac's screen is kept unless the person chose the list, and a session
/// that ends while the list shows leaves the kept picture as it was. Only for a saved Mac: only
/// its tile shows a picture. (iOS also requires the scene to be active; this client has one
/// window, so that condition is always true while it streams.)
pub fn takes_preview(style: Style, saved: bool) -> bool {
    style == Style::Tiles && saved
}

/// The picture's size in pixels for a video of `video` pixels: at most `PREVIEW_POINTS` ×
/// `PREVIEW_SCALE` wide, never wider than the video, in its shape, the height rounded down (at
/// least a pixel). Nil for no video.
pub fn preview_pixels(video_w: f64, video_h: f64) -> Option<(u32, u32)> {
    if !(video_w.is_finite() && video_h.is_finite()) || video_w < 1.0 || video_h < 1.0 {
        return None;
    }
    let width = (PREVIEW_POINTS * PREVIEW_SCALE).min(video_w.floor());
    let height = (video_h * width / video_w).floor().max(1.0);
    Some((width as u32, height as u32))
}

/// How many tile columns fit `width`: 2 columns at 340 pt and wider, 1 column on narrower
/// screens or at accessibility text sizes.
pub fn columns(for_width: f32, accessible_text: bool) -> usize {
    if !accessible_text && for_width >= TWO_COLUMN_MIN_WIDTH {
        2
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn groups(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn the_default_style_is_tiles_and_a_stored_choice_wins() {
        assert_eq!(Style::default(), Style::Tiles);
        assert_eq!(Style::stored(None), Style::Tiles);
        assert_eq!(Style::stored(Some("")), Style::Tiles);
        assert_eq!(Style::stored(Some("grid")), Style::Tiles);
        assert_eq!(Style::stored(Some("List")), Style::Tiles);
        assert_eq!(Style::stored(Some(" list")), Style::Tiles);
        assert_eq!(Style::stored(Some("list")), Style::List);
        assert_eq!(Style::stored(Some("tiles")), Style::Tiles);
        assert_eq!(Style::List.toggled(), Style::Tiles);
        assert_eq!(Style::Tiles.toggled(), Style::List);
        let mut shown = Style::default();
        for _ in 0..4 {
            shown = shown.toggled();
        }
        assert_eq!(shown, Style::default());
    }

    #[test]
    fn a_picture_is_kept_only_while_tiles_show_a_saved_mac() {
        for (style, saved, want) in [
            (Style::Tiles, true, true),
            (Style::Tiles, false, false),
            (Style::List, true, false),
            (Style::List, false, false),
        ] {
            assert_eq!(takes_preview(style, saved), want);
        }
    }

    #[test]
    fn a_style_change_never_deletes_a_picture() {
        let saved: HashSet<String> = ["M1", "M2"].iter().map(|s| s.to_string()).collect();
        let on_disk = vec![
            "M1.jpg".to_string(),
            "M2.jpg".to_string(),
            "GONE.jpg".to_string(),
        ];
        let to_list = preview_plan(Style::List, &on_disk, &saved);
        assert_eq!(
            to_list,
            PreviewPlan {
                delete: vec!["GONE.jpg".to_string()],
                show: vec![],
            }
        );
        let back = preview_plan(Style::Tiles, &on_disk, &saved);
        assert_eq!(back.show, vec!["M1".to_string(), "M2".to_string()]);
        assert_eq!(
            preview_plan(Style::Tiles, &["M2.jpg".to_string()], &saved).show,
            vec!["M2".to_string()]
        );
        assert_eq!(
            preview_plan(
                Style::Tiles,
                &["M1.jpg".to_string(), "M2.jpg".to_string()],
                &["M1".to_string()].iter().cloned().collect()
            ),
            PreviewPlan {
                delete: vec!["M2.jpg".to_string()],
                show: vec!["M1".to_string()],
            }
        );
        // Files that are not a saved Mac's own .jpg never show, and only stale .jpgs are deleted.
        assert_eq!(
            preview_plan(
                Style::Tiles,
                &[
                    "M1.png".to_string(),
                    "M1.jpg.jpg".to_string(),
                    ".jpg".to_string(),
                    "M2.jpg".to_string()
                ],
                &saved
            ),
            PreviewPlan {
                delete: vec!["M1.jpg.jpg".to_string(), ".jpg".to_string()],
                show: vec!["M2".to_string()],
            }
        );
        assert_eq!(
            preview_plan(Style::Tiles, &[], &saved),
            PreviewPlan {
                delete: vec![],
                show: vec![],
            }
        );
        assert_eq!(
            preview_plan(
                Style::Tiles,
                &["M2.jpg".to_string(), "M1.jpg".to_string()],
                &saved
            )
            .show,
            vec!["M1".to_string(), "M2".to_string()]
        );
    }

    #[test]
    fn every_row_of_one_mac_shows_that_macs_one_picture() {
        // tileMac: the row's tag names its Mac before any name does.
        fn tile_mac(mac_id: Option<&str>, saved_by_name: Option<&str>) -> Option<String> {
            mac_id
                .map(str::to_string)
                .or_else(|| saved_by_name.map(str::to_string))
        }
        assert_eq!(tile_mac(Some("M1"), Some("M2")), Some("M1".to_string()));
        assert_eq!(tile_mac(None, Some("M1")), Some("M1".to_string()));
        assert_eq!(tile_mac(None, None), None);
    }

    #[test]
    fn group_names_clean_the_way_ios_cleans_them() {
        assert_eq!(clean_group(None), None);
        assert_eq!(clean_group(Some("   \n\t ")), None);
        assert_eq!(
            clean_group(Some("  Work \n Office ")),
            Some("Work Office".to_string())
        );
        assert_eq!(
            clean_group(Some(&"A".repeat(40))).unwrap().len(),
            MAX_GROUP_LENGTH
        );
        assert_eq!(
            clean_group(Some(&format!("{} x", "B".repeat(31)))),
            Some("B".repeat(31))
        );
        assert_eq!(clean_group(Some("Other")), None);
        assert_eq!(clean_group(Some(" other ")), None);
        assert_eq!(clean_group(Some("OTHER")), None);
        assert_eq!(clean_group(Some("Others")), Some("Others".to_string()));
        assert_eq!(
            clean_group(Some("Other Macs")),
            Some("Other Macs".to_string())
        );
        assert_eq!(clean_group(Some("home")), Some("Home".to_string()));
        assert_eq!(clean_group(Some("WORK")), Some("Work".to_string()));
        assert_eq!(
            clean_group(Some(" personal ")),
            Some("Personal".to_string())
        );
    }

    #[test]
    fn setting_a_group_stores_cleaned_names_and_blank_removes() {
        let mut g = groups(&[("M1", "Work"), ("M2", "Home")]);
        assert_eq!(encode_groups(&g), r#"{"M1":"Work","M2":"Home"}"#);
        assert_eq!(decode_groups(Some(&encode_groups(&g))), g);
        g = setting_group(Some("   "), "M1", &g);
        assert_eq!(g, groups(&[("M2", "Home")]));
        assert!(setting_group(Some("other"), "M2", &g).is_empty());
        assert_eq!(
            decode_groups(Some(r#"{"":"Work","M1":"   ","M2":"Lab","M3":"Other"}"#)),
            groups(&[("M2", "Lab")])
        );
        assert_eq!(
            setting_group(Some("home office"), "M3", &groups(&[("M1", "Home Office")])),
            groups(&[("M1", "Home Office"), ("M3", "Home Office")])
        );
        assert_eq!(
            setting_group(Some("Lab"), "M3", &groups(&[("M1", "Studio")])),
            groups(&[("M1", "Studio"), ("M3", "Lab")])
        );
        assert!(decode_groups(None).is_empty());
    }

    #[test]
    fn available_groups_are_presets_then_custom_names_finder_sorted() {
        assert_eq!(
            available_groups(&HashMap::new()),
            vec!["Home", "Work", "Personal"]
        );
        assert_eq!(
            available_groups(&groups(&[
                ("M1", "Studio"),
                ("M2", "Work"),
                ("M3", "Client")
            ])),
            vec!["Home", "Work", "Personal", "Client", "Studio"]
        );
        assert_eq!(
            available_groups(&groups(&[
                ("M1", "lab"),
                ("M2", "Attic"),
                ("M3", "Room 10"),
                ("M4", "Room 9")
            ])),
            vec!["Home", "Work", "Personal", "Attic", "lab", "Room 9", "Room 10"]
        );
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct Row {
        name: &'static str,
        mac_id: Option<&'static str>,
    }

    fn sample_rows() -> Vec<Row> {
        vec![
            Row {
                name: "A",
                mac_id: Some("M1"),
            },
            Row {
                name: "B",
                mac_id: Some("M2"),
            },
            Row {
                name: "C",
                mac_id: None,
            },
            Row {
                name: "D",
                mac_id: Some("M3"),
            },
        ]
    }

    #[test]
    fn sections_keep_the_flat_list_when_nothing_is_grouped() {
        let rows = sample_rows();
        assert!(sections(
            &[],
            |r: &Row| r.mac_id.map(str::to_string),
            &groups(&[("M1", "Work")])
        )
        .is_empty());
        assert_eq!(
            sections(
                &rows,
                |r: &Row| r.mac_id.map(str::to_string),
                &HashMap::new()
            ),
            vec![Section {
                title: None,
                items: rows.clone()
            }]
        );
        assert_eq!(
            sections(
                &rows,
                |r: &Row| r.mac_id.map(str::to_string),
                &groups(&[("OTHER", "Work")])
            ),
            vec![Section {
                title: None,
                items: rows.clone()
            }]
        );
    }

    #[test]
    fn grouped_sections_come_in_preset_order_then_other() {
        let rows = sample_rows();
        let grouped = sections(
            &rows,
            |r: &Row| r.mac_id.map(str::to_string),
            &groups(&[("M1", "Work"), ("M3", "Work"), ("M2", "Home")]),
        );
        assert_eq!(
            grouped,
            vec![
                Section {
                    title: Some("Home".to_string()),
                    items: vec![rows[1].clone()],
                },
                Section {
                    title: Some("Work".to_string()),
                    items: vec![rows[0].clone(), rows[3].clone()],
                },
                Section {
                    title: Some("Other".to_string()),
                    items: vec![rows[2].clone()],
                },
            ]
        );
        let customs = sections(
            &rows,
            |r: &Row| r.mac_id.map(str::to_string),
            &groups(&[("M1", "Studio"), ("M2", "Client"), ("M3", "Personal")]),
        );
        assert_eq!(
            customs.iter().map(|s| s.title.clone()).collect::<Vec<_>>(),
            vec![
                Some("Personal".to_string()),
                Some("Client".to_string()),
                Some("Studio".to_string()),
                Some("Other".to_string()),
            ]
        );
        // The sections' order does not follow the rows' order.
        let reversed: Vec<Row> = rows.iter().rev().cloned().collect();
        assert_eq!(
            sections(
                &reversed,
                |r: &Row| r.mac_id.map(str::to_string),
                &groups(&[("M1", "Studio"), ("M2", "Client"), ("M3", "Personal")]),
            )
            .iter()
            .map(|s| s.title.clone())
            .collect::<Vec<_>>(),
            vec![
                Some("Personal".to_string()),
                Some("Client".to_string()),
                Some("Studio".to_string()),
                Some("Other".to_string()),
            ]
        );
        assert_eq!(
            sections(
                &rows[..2],
                |r: &Row| r.mac_id.map(str::to_string),
                &groups(&[("M1", "Home"), ("M2", "Home")]),
            ),
            vec![Section {
                title: Some("Home".to_string()),
                items: rows[..2].to_vec(),
            }]
        );
    }

    #[test]
    fn preview_filenames_refuse_traversal_and_stale_files_are_listed() {
        assert_eq!(
            preview_file_name("041061050R3GG28A"),
            Some("041061050R3GG28A.jpg".to_string())
        );
        assert_eq!(preview_file_name(""), None);
        assert_eq!(preview_file_name("../secret"), None);
        assert_eq!(preview_file_name("a/b"), None);
        assert_eq!(preview_file_name(".hidden"), None);
        assert_eq!(preview_file_name(&"A".repeat(129)), None);
        let files = vec![
            "M1.jpg".to_string(),
            "M2.jpg".to_string(),
            "notes.txt".to_string(),
            "M3.jpg".to_string(),
        ];
        let keeping: HashSet<String> = ["M1", "M3"].iter().map(|s| s.to_string()).collect();
        assert_eq!(stale_preview_files(&files, &keeping), vec!["M2.jpg"]);
    }

    #[test]
    fn tile_columns_follow_width_and_text_size() {
        assert_eq!(columns(380.0, false), 2);
        assert_eq!(columns(340.0, false), 2);
        assert_eq!(columns(339.0, false), 1);
        assert_eq!(columns(380.0, true), 1);
    }

    #[test]
    fn preview_pixels_are_at_most_640_wide_in_the_videos_shape() {
        assert_eq!(preview_pixels(3024.0, 1964.0), Some((640, 415)));
        assert_eq!(preview_pixels(1920.0, 1080.0), Some((640, 360)));
        assert_eq!(preview_pixels(6016.0, 3384.0), Some((640, 360)));
        assert_eq!(preview_pixels(1512.0, 982.0), Some((640, 415)));
        assert_eq!(preview_pixels(640.0, 400.0), Some((640, 400)));
        assert_eq!(preview_pixels(641.0, 401.0), Some((640, 400)));
        assert_eq!(preview_pixels(500.0, 300.0), Some((500, 300)));
        assert_eq!(preview_pixels(1.0, 1.0), Some((1, 1)));
        assert_eq!(preview_pixels(1080.0, 1920.0), Some((640, 1137)));
        assert_eq!(preview_pixels(7680.0, 1.0), Some((640, 1)));
        assert_eq!(preview_pixels(0.0, 100.0), None);
        assert_eq!(preview_pixels(100.0, 0.0), None);
        assert_eq!(preview_pixels(-5.0, 10.0), None);
        assert_eq!(preview_pixels(0.5, 10.0), None);
        assert_eq!(preview_pixels(f64::INFINITY, 10.0), None);
        assert_eq!(preview_pixels(10.0, f64::NAN), None);
    }
}
