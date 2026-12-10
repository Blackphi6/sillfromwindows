//! OWNER: worker U1. The connect screen and pairing (iOSClient/ContentView.swift ConnectScreen,
//! AddMacCard.swift), for mouse and keyboard.
use std::collections::HashMap;
use std::sync::mpsc::Sender;

use egui::{
    vec2, Align2, Color32, CornerRadius, FontId, Key, Modifiers, Rect, RichText, Role, Sense,
    Stroke, StrokeKind, TextEdit, TextureHandle, Ui, UiBuilder, WidgetInfo,
};
use sill_net::damm;

use crate::connection_list::{self, Style};
use crate::model::{AppModel, Command, MacRow, PairingState, Picture};
use crate::theme;
use crate::ui::widgets;

const COLUMN_MAX: f32 = 520.0;
const ROW_HEIGHT: f32 = 52.0;
const SIDE: f32 = 16.0;
const SIZE_BODY: f32 = 13.0;
const SIZE_ROW: f32 = 15.0;
const SIZE_TITLE: f32 = 24.0;

#[derive(Default)]
pub struct ConnectUi {
    adding: bool,
    address: String,
    code: String,
    /// Focus the Address field on the frame the card opens.
    focus_address: bool,
    /// Focus the Code field instead, when the card opens with the address already filled.
    focus_code: bool,
    /// The last PairingState seen, to open the card when a Mac shows its code.
    last_code_shown: bool,
    /// The card was opened by a discovered Mac showing its code, not by hand: once pairing
    /// is back to idle (paired, streamed, disconnected) the card is stale and closes itself,
    /// so the spent code is not left on screen (found live 2026-12-10).
    card_from_ask: bool,
    /// The saved Mac whose New Group dialog is up (ContentView.swift:1190-1200).
    new_group_for: Option<String>,
    new_group_name: String,
    /// A tile's preview picture, uploaded once per generation (as stream.rs does thumbnails).
    textures: HashMap<String, (u64, TextureHandle)>,
}

impl ConnectUi {
    pub fn show(&mut self, ui: &mut Ui, model: &AppModel, tx: &Sender<Command>) {
        let c = &model.connect;
        let shown = matches!(c.pairing, PairingState::CodeShown { .. });
        if shown && !self.last_code_shown {
            self.open_card();
            self.card_from_ask = true;
            // A discovered Mac's ask already reached it: fill its address in, so the card
            // asks only for the code (live 2026-12-10 it asked for both).
            if let PairingState::CodeShown {
                address: Some(address),
                ..
            } = &c.pairing
            {
                self.address = address.clone();
                self.focus_address = false;
                self.focus_code = true;
            }
        }
        self.last_code_shown = shown;
        if self.card_from_ask && matches!(c.pairing, PairingState::Idle) {
            self.adding = false;
            self.card_from_ask = false;
            self.code.clear();
            self.address.clear();
        }

        egui::Panel::bottom("connect-footer")
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .inner_margin(egui::Margin::symmetric(16, 12)),
            )
            .show(ui, footer);

        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let avail = ui.available_width();
                    let w = (avail - 2.0 * SIDE).clamp(0.0, COLUMN_MAX);
                    let left = ui.max_rect().left() + (avail - w) / 2.0;
                    let rect = Rect::from_min_size(
                        egui::pos2(left, ui.cursor().top() + 24.0),
                        vec2(w, 0.0),
                    );
                    let rect = Rect::from_min_max(rect.min, egui::pos2(rect.max.x, f32::INFINITY));
                    let used = ui
                        .scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                            ui.set_width(w);
                            self.column(ui, model, tx);
                        })
                        .response
                        .rect;
                    ui.allocate_rect(
                        Rect::from_min_max(
                            egui::pos2(left, ui.cursor().top()),
                            egui::pos2(left + w, used.bottom() + 16.0),
                        ),
                        Sense::hover(),
                    );
                });
        });
        self.new_group_dialog(ui, tx);
    }

    fn open_card(&mut self) {
        self.adding = true;
        self.focus_address = true;
    }

    fn close_card(&mut self, tx: &Sender<Command>) {
        self.adding = false;
        self.card_from_ask = false;
        self.code.clear();
        self.address.clear();
        let _ = tx; // Cancel only folds the card; a pairing in flight is the controller's.
    }

    fn column(&mut self, ui: &mut Ui, model: &AppModel, tx: &Sender<Command>) {
        let c = &model.connect;
        let title = if self.adding {
            "Add a Mac"
        } else {
            "Connect to a Mac"
        };
        // The title, with the list/tiles switch beside it (ContentView.swift:1292-1306): always
        // shown, whichever style is on and whether or not a Mac is listed; only the card, which
        // takes the title's place, leaves it out.
        ui.horizontal(|ui| {
            ui.add(
                egui::Label::new(RichText::new(title).size(SIZE_TITLE).strong())
                    .wrap_mode(egui::TextWrapMode::Wrap),
            )
            .widget_info(|| WidgetInfo::labeled(Role::Label, true, title));
            if !self.adding {
                let (label, next) = match c.style {
                    Style::Tiles => ("Show as list", Style::List),
                    Style::List => ("Show as tiles", Style::Tiles),
                };
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let switch = ui.add(
                        egui::Button::new(
                            RichText::new(label).size(SIZE_BODY).color(theme::ACCENT),
                        )
                        .frame(false)
                        .min_size(vec2(0.0, theme::MIN_TARGET)),
                    );
                    switch.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
                    if switch.clicked() {
                        let _ = tx.send(Command::SetConnectStyle(next));
                    }
                });
            }
        });
        if !c.status.is_empty() {
            ui.add(egui::Label::new(
                RichText::new(&c.status).size(SIZE_BODY).color(theme::MUTED),
            ));
        }
        if let Some(n) = &c.notice {
            ui.add(egui::Label::new(
                RichText::new(n).size(SIZE_BODY).color(theme::TEXT),
            ));
        }
        ui.add_space(theme::GAP);

        if self.adding {
            self.card(ui, model, tx);
            return;
        }

        if c.rows.is_empty() && !c.nothing_found {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().color(theme::MUTED));
                ui.label(
                    RichText::new("Looking for Macs…")
                        .size(SIZE_BODY)
                        .color(theme::MUTED),
                );
            });
        }
        // Every row of one Mac in its group (ConnectionList.swift `sections`): the groups in
        // their order, each keeping the rows' order, then Other for the rest. With no group
        // anywhere, one unnamed section — the flat list as before.
        let sections = connection_list::sections(&c.rows, |r| r.mac_id.clone(), &c.groups);
        let tiles = c.style == Style::Tiles;
        let cols = if tiles {
            connection_list::columns(ui.available_width(), false)
        } else {
            1
        };
        for section in &sections {
            if let Some(title) = &section.title {
                widgets::group_title(ui, title);
            }
            if tiles {
                for chunk in section.items.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        let w = (ui.available_width() - 10.0 * (cols - 1) as f32) / cols as f32;
                        for row in chunk {
                            self.tile(ui, row, model, tx, w);
                        }
                    });
                    ui.add_space(10.0);
                }
            } else {
                for row in &section.items {
                    self.row(ui, row, model, tx);
                }
            }
        }
        if c.public_network {
            problem_line(
                ui,
                "Windows is treating this network as public, so Sill can’t find your Mac. Set it to Private in Settings › Network & internet.",
            );
        }
        if c.nothing_found && c.rows.is_empty() {
            ui.add(egui::Label::new(
                RichText::new(
                    "Your Mac has to be on the same network as this PC, with Sill open. If it isn’t, use Add a Mac… with an address from your VPN, such as Tailscale.",
                )
                .size(SIZE_BODY)
                .color(theme::MUTED),
            ));
        }
        pairing_state(ui, &c.pairing);
        ui.add_space(theme::GAP);
        let add = ui.add(
            egui::Button::new(
                RichText::new("Add a Mac…")
                    .size(SIZE_ROW)
                    .color(theme::ACCENT)
                    .strong(),
            )
            .frame(false)
            .min_size(vec2(0.0, theme::MIN_TARGET)),
        );
        add.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Add a Mac"));
        if add.clicked() {
            self.open_card();
        }
    }

    fn row(&mut self, ui: &mut Ui, row: &MacRow, model: &AppModel, tx: &Sender<Command>) {
        let w = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(vec2(w, ROW_HEIGHT), Sense::click());
        let label = match &row.word {
            Some(word) => format!("{}, {}", row.name, word),
            None => row.name.clone(),
        };
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
        let lit = row.busy || resp.hovered();
        let fill = if lit {
            theme::CONTROL_OPEN
        } else {
            theme::CONTROL
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(theme::RADIUS), fill);
        if resp.has_focus() {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(theme::RADIUS),
                Stroke::new(2.0, theme::ACCENT),
                StrokeKind::Inside,
            );
        }
        let icon = Rect::from_center_size(
            egui::pos2(rect.left() + 28.0, rect.center().y),
            vec2(26.0, 20.0),
        );
        desktop_icon(
            ui,
            icon,
            if row.busy {
                theme::ACCENT
            } else {
                theme::BAR_LABEL
            },
        );

        let mut right = rect.right() - 14.0;
        let mut word_w = 0.0;
        if let Some(word) = &row.word {
            let g = ui.painter().layout_no_wrap(
                word.clone(),
                FontId::proportional(SIZE_BODY),
                theme::MUTED,
            );
            word_w = g.size().x;
            ui.painter().galley(
                egui::pos2(right - word_w, rect.center().y - g.size().y / 2.0),
                g,
                theme::MUTED,
            );
            right -= word_w + 12.0;
        }
        let name_left = rect.left() + 56.0;
        let max_w = (right - name_left).max(20.0);
        let mut job = egui::text::LayoutJob::single_section(
            row.name.clone(),
            egui::TextFormat::simple(FontId::proportional(SIZE_ROW), theme::TEXT),
        );
        job.wrap.max_width = max_w;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        job.wrap.overflow_character = Some('…');
        let g = ui.painter().layout_job(job);
        let truncated = g.size().x > max_w - 1.0
            || g.rows.len() > 1
            || row.name.chars().count() > g.text().chars().count();
        ui.painter().galley(
            egui::pos2(name_left, rect.center().y - g.size().y / 2.0),
            g,
            theme::TEXT,
        );
        let _ = word_w;

        let resp = if truncated {
            resp.on_hover_text(&row.name)
        } else {
            resp
        };
        if resp.clicked() {
            let _ = tx.send(Command::Connect(row.id.clone()));
        }
        let mut new_group_for = self.new_group_for.take();
        resp.context_menu(|ui| {
            row_menu(ui, row, model, tx, &mut new_group_for);
        });
        self.new_group_for = new_group_for;
    }

    /// A tile (ContentView.swift:1522-1575): the Mac's last-frame preview picture, or the
    /// desktop icon where there is none, with the name and the word under it. The band sets the
    /// size; the picture fills it and is clipped to it, so a wide picture never widens the tile.
    fn tile(
        &mut self,
        ui: &mut Ui,
        row: &MacRow,
        model: &AppModel,
        tx: &Sender<Command>,
        width: f32,
    ) {
        const BAND_H: f32 = 92.0;
        const TEXT_H: f32 = 48.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(width, BAND_H + TEXT_H), Sense::click());
        let label = match &row.word {
            Some(word) => format!("{}, {}", row.name, word),
            None => row.name.clone(),
        };
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
        let lit = row.busy || resp.hovered();
        // The picture and its crop, before any painter borrow: `ui.put` below needs `ui`.
        let preview = row.mac_id.as_ref().and_then(|id| {
            model.connect.previews.get(id).map(|pic| {
                let tex = self.preview_texture(ui.ctx(), id, pic);
                let (pw, ph) = (pic.width as f32, pic.height as f32);
                let (bw, bh) = (width, BAND_H);
                let (u0, v0, u1, v1) = if pw / ph > bw / bh {
                    let u = (bw / bh * ph) / pw;
                    ((1.0 - u) / 2.0, 0.0, (1.0 + u) / 2.0, 1.0)
                } else {
                    let v = (bh / bw * pw) / ph;
                    (0.0, (1.0 - v) / 2.0, 1.0, (1.0 + v) / 2.0)
                };
                (
                    tex,
                    vec2(pw, ph),
                    Rect::from_min_max(egui::pos2(u0, v0), egui::pos2(u1, v1)),
                )
            })
        });
        let band = Rect::from_min_max(rect.min, egui::pos2(rect.max.x, rect.min.y + BAND_H));
        {
            let p = ui.painter();
            p.rect_filled(
                rect,
                CornerRadius::same(theme::RADIUS),
                if lit {
                    theme::CONTROL_OPEN
                } else {
                    theme::CONTROL
                },
            );
            p.rect_filled(
                band,
                CornerRadius {
                    nw: theme::RADIUS,
                    ne: theme::RADIUS,
                    sw: 0,
                    se: 0,
                },
                theme::ICON_FALLBACK,
            );
        }
        if let Some((tex, size, uv)) = preview {
            // Scaled to fill: crop the picture's longer side, never stretch it. An Image
            // widget (not a raw painter image) so the picture is clipped to the band's
            // rounded top corners, as iOS clips it to the tile.
            ui.put(
                band,
                egui::Image::new(egui::load::SizedTexture::new(tex.id(), size))
                    .uv(uv)
                    .fit_to_exact_size(band.size())
                    // The uv above already cropped the picture to the band's shape, so
                    // the exact size is the picture's own aspect; do not letterbox it.
                    .maintain_aspect_ratio(false)
                    .corner_radius(CornerRadius {
                        nw: theme::RADIUS,
                        ne: theme::RADIUS,
                        sw: 0,
                        se: 0,
                    })
                    .sense(Sense::hover()),
            );
        } else {
            let icon = Rect::from_center_size(band.center(), vec2(26.0, 20.0));
            desktop_icon(
                ui,
                icon,
                Color32::from_rgba_premultiplied(255, 255, 255, 216),
            );
        }
        let text_top = band.bottom() + 8.0;
        let mut job = egui::text::LayoutJob::single_section(
            row.name.clone(),
            egui::TextFormat::simple(FontId::proportional(14.0), theme::TEXT),
        );
        job.wrap.max_width = width - 20.0;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        job.wrap.overflow_character = Some('…');
        let g = ui.painter().layout_job(job);
        ui.painter()
            .galley(egui::pos2(rect.left() + 10.0, text_top), g, theme::TEXT);
        if let Some(word) = &row.word {
            let g = ui.painter().layout_no_wrap(
                word.clone(),
                FontId::proportional(SIZE_BODY - 1.0),
                theme::MUTED,
            );
            ui.painter().galley(
                egui::pos2(rect.left() + 10.0, text_top + 20.0),
                g,
                theme::MUTED,
            );
        }
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(theme::RADIUS),
            Stroke::new(
                1.0,
                if lit {
                    Color32::from_rgba_premultiplied(155, 183, 255, 140)
                } else {
                    theme::HAIRLINE
                },
            ),
            StrokeKind::Inside,
        );
        if resp.has_focus() {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(theme::RADIUS),
                Stroke::new(2.0, theme::ACCENT),
                StrokeKind::Inside,
            );
        }
        if resp.clicked() {
            let _ = tx.send(Command::Connect(row.id.clone()));
        }
        let mut new_group_for = self.new_group_for.take();
        resp.context_menu(|ui| {
            row_menu(ui, row, model, tx, &mut new_group_for);
        });
        self.new_group_for = new_group_for;
    }

    /// A tile's preview picture as a texture, uploaded once per generation (as stream.rs does
    /// for its thumbnails).
    fn preview_texture(
        &mut self,
        ctx: &egui::Context,
        mac_id: &str,
        pic: &Picture,
    ) -> TextureHandle {
        if let Some((g, h)) = self.textures.get(mac_id) {
            if *g == pic.generation {
                return h.clone();
            }
        }
        let img = egui::ColorImage::from_rgba_unmultiplied(
            [pic.width as usize, pic.height as usize],
            &pic.rgba,
        );
        let h = ctx.load_texture(
            format!("preview:{mac_id}"),
            img,
            egui::TextureOptions::LINEAR,
        );
        self.textures
            .insert(mac_id.to_string(), (pic.generation, h.clone()));
        h
    }

    /// The New Group dialog (ContentView.swift:1190-1200): a "Name" field with Add / Cancel;
    /// Add is disabled for a blank name or "Other", where the Macs with no group already are.
    fn new_group_dialog(&mut self, ui: &mut Ui, tx: &Sender<Command>) {
        let Some(mac_id) = self.new_group_for.clone() else {
            return;
        };
        let mut add: Option<String> = None;
        let mut cancelled = false;
        egui::Window::new("New Group")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ui.ctx(), |ui| {
                ui.add(
                    TextEdit::singleline(&mut self.new_group_name)
                        .hint_text("Name")
                        .desired_width(280.0)
                        .margin(vec2(10.0, 8.0)),
                );
                ui.add_space(theme::GAP);
                ui.horizontal(|ui| {
                    let ready = connection_list::clean_group(Some(&self.new_group_name)).is_some();
                    let add_button = ui.add_enabled(
                        ready,
                        egui::Button::new(
                            RichText::new("Add")
                                .size(SIZE_ROW)
                                .strong()
                                .color(Color32::BLACK),
                        )
                        .fill(theme::ACCENT)
                        .min_size(vec2(96.0, 40.0)),
                    );
                    if add_button.clicked() {
                        add = Some(self.new_group_name.clone());
                    }
                    let cancel = ui.add(
                        egui::Button::new(RichText::new("Cancel").size(SIZE_ROW))
                            .frame(false)
                            .min_size(vec2(0.0, theme::MIN_TARGET)),
                    );
                    if cancel.clicked()
                        || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
                    {
                        cancelled = true;
                    }
                });
            });
        if let Some(name) = add {
            let _ = tx.send(Command::SetGroup {
                mac_id,
                group: Some(name),
            });
            self.new_group_for = None;
            self.new_group_name.clear();
        } else if cancelled {
            self.new_group_for = None;
            self.new_group_name.clear();
        }
    }

    fn card(&mut self, ui: &mut Ui, model: &AppModel, tx: &Sender<Command>) {
        let pairing = &model.connect.pairing;
        let working = matches!(
            pairing,
            PairingState::Working(_) | PairingState::Paired { .. }
        );
        let shown = match pairing {
            PairingState::CodeShown { mac, .. } => Some(mac.clone()),
            _ => None,
        };
        ui.add(egui::Label::new(
            RichText::new(match &shown {
                Some(mac) => format!("{mac} is showing a code now. Type it here."),
                None => "Pair once, and Sill reaches your Mac from anywhere, through your VPN or the internet.".to_string(),
            })
            .size(SIZE_BODY)
            .color(theme::MUTED),
        ));
        if shown.is_none() {
            ui.add(egui::Label::new(
                RichText::new("On your Mac, choose Pair iPhone or iPad… in the Sill menu, then type the address and code it shows.")
                    .size(SIZE_BODY)
                    .color(theme::TEXT),
            ));
        }
        ui.add_space(theme::GAP);

        let mut link: Option<String> = None;
        ui.add_enabled_ui(!working, |ui| {
            let addr_label = ui.label(RichText::new("Address").size(SIZE_BODY).color(theme::MUTED));
            let addr = ui.add(
                TextEdit::singleline(&mut self.address)
                    .hint_text("100.101.102.103 or mac.example.net")
                    .desired_width(f32::INFINITY)
                    .margin(vec2(10.0, 8.0)),
            );
            addr.clone().labelled_by(addr_label.id);
            if self.focus_address {
                addr.request_focus();
                self.focus_address = false;
            }
            let focus_code = std::mem::take(&mut self.focus_code);
            let code_label = ui.label(RichText::new("Code").size(SIZE_BODY).color(theme::MUTED));
            let code = ui.add(
                TextEdit::singleline(&mut self.code)
                    .hint_text("0000 0000 0000")
                    .font(egui::TextStyle::Monospace)
                    .desired_width(f32::INFINITY)
                    .margin(vec2(10.0, 8.0)),
            );
            code.clone().labelled_by(code_label.id);
            if focus_code {
                code.request_focus();
            }
            if code.changed() {
                let before = self.code.clone();
                let digits: String = before
                    .chars()
                    .filter(|c| c.is_ascii_digit())
                    .take(damm::LENGTH)
                    .collect();
                let grouped = damm::grouped(&digits);
                if grouped != before {
                    self.code = grouped;
                    if let Some(mut st) = TextEdit::load_state(ui.ctx(), code.id) {
                        let end = egui::text::CCursor::new(self.code.chars().count());
                        st.cursor
                            .set_char_range(Some(egui::text::CCursorRange::one(end)));
                        st.store(ui.ctx(), code.id);
                    }
                }
            }
            for s in [&self.address, &self.code] {
                if s.trim_start().starts_with("sill://pair") {
                    link = Some(s.trim().to_string());
                }
            }
            let enter =
                (addr.lost_focus() || code.lost_focus()) && ui.input(|i| i.key_pressed(Key::Enter));
            let checked = damm::check(&self.code);
            if let Err(damm::Problem::Typo) = checked {
                problem_line(ui, "That code has a typo. Check it against your Mac.");
            }
            ui.add_space(theme::GAP);
            let ready = checked.is_ok() && !self.address.trim().is_empty();
            let pair = ui.add_enabled(
                ready,
                egui::Button::new(
                    RichText::new("Pair")
                        .size(SIZE_ROW)
                        .strong()
                        .color(Color32::BLACK),
                )
                .fill(theme::ACCENT)
                .min_size(vec2(96.0, 40.0)),
            );
            pair.widget_info(|| WidgetInfo::labeled(Role::Button, ready, "Pair"));
            if (pair.clicked() || (enter && ready)) && link.is_none() {
                if let Ok(code) = checked {
                    let _ = tx.send(Command::PairWithCode {
                        addr: self.address.trim().to_string(),
                        code,
                    });
                }
            }
        });
        for ev in ui.input(|i| i.events.clone()) {
            if let egui::Event::Paste(t) = ev {
                if t.trim_start().starts_with("sill://pair") {
                    link = Some(t.trim().to_string());
                }
            }
        }
        if let Some(l) = link {
            let _ = tx.send(Command::PairWithLink(l));
            self.address.clear();
            self.code.clear();
        }

        if shown.is_none() {
            pairing_state(ui, pairing);
        }
        ui.add_space(theme::GAP);
        let cancel = ui.add(
            egui::Button::new(
                RichText::new("Cancel")
                    .size(SIZE_ROW)
                    .color(theme::ACCENT)
                    .strong(),
            )
            .frame(false)
            .min_size(vec2(0.0, theme::MIN_TARGET)),
        );
        cancel.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Cancel"));
        if cancel.clicked() || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.close_card(tx);
        }
    }
}

/// A saved Mac's row or tile menu (ContentView.swift:1444-1483,1505,1574): Connect (a Remote
/// row) or Connect Remotely (its network row, to try the VPN path at home), Group, Show as
/// Tiles/List, Remove Preview Picture, and Forget. Other Macs' rows have no menu beyond
/// Connect: they are not saved, so there is no group, picture or record to act on.
/// Windows note: the Group picker is a submenu (egui has no SwiftUI Picker); the menu is a
/// right-click menu, as the matrix says.
fn row_menu(
    ui: &mut Ui,
    row: &MacRow,
    model: &AppModel,
    tx: &Sender<Command>,
    new_group_for: &mut Option<String>,
) {
    if ui.button("Connect").clicked() {
        let _ = tx.send(Command::Connect(row.id.clone()));
        ui.close();
    }
    let Some(id) = row.mac_id.clone() else {
        return;
    };
    if ui.button("Connect Remotely").clicked() {
        let _ = tx.send(Command::ConnectRemotely(id.clone()));
        ui.close();
    }
    let current = model
        .connect
        .groups
        .get(&id)
        .and_then(|g| connection_list::clean_group(Some(g)));
    let current_label = match &current {
        Some(g) => format!("Group: {g}"),
        None => "Group".to_string(),
    };
    ui.menu_button(current_label, |ui| {
        let mut picked: Option<Option<String>> = None;
        if ui
            .button(if current.is_none() {
                "✓ None"
            } else {
                "None"
            })
            .clicked()
        {
            picked = Some(None);
        }
        for group in connection_list::available_groups(&model.connect.groups) {
            let label = if current.as_deref() == Some(group.as_str()) {
                format!("✓ {group}")
            } else {
                group.clone()
            };
            if ui.button(label).clicked() {
                picked = Some(Some(group));
            }
        }
        ui.separator();
        if ui.button("New Group…").clicked() {
            *new_group_for = Some(id.clone());
            ui.close();
        }
        if let Some(group) = picked {
            let _ = tx.send(Command::SetGroup {
                mac_id: id.clone(),
                group,
            });
            ui.close();
        }
    });
    let next = model.connect.style.toggled();
    if ui
        .button(match next {
            Style::Tiles => "Show as Tiles",
            Style::List => "Show as List",
        })
        .clicked()
    {
        let _ = tx.send(Command::SetConnectStyle(next));
        ui.close();
    }
    if model.connect.style == Style::Tiles
        && model.connect.previews.contains_key(&id)
        && ui.button("Remove Preview Picture").clicked()
    {
        let _ = tx.send(Command::RemovePreview(id.clone()));
        ui.close();
    }
    if ui.button(format!("Forget {}", row.name)).clicked() {
        let _ = tx.send(Command::Forget(id.clone()));
        ui.close();
    }
}

fn pairing_state(ui: &mut Ui, p: &PairingState) {
    match p {
        PairingState::Idle => {}
        PairingState::Working(words) => {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().color(theme::MUTED));
                ui.label(RichText::new(words).size(SIZE_BODY).color(theme::MUTED));
            });
        }
        PairingState::CodeShown { mac, .. } => {
            ui.label(
                RichText::new(format!("{mac} is showing a code now."))
                    .size(SIZE_BODY)
                    .color(theme::TEXT),
            );
        }
        PairingState::Paired { mac } => {
            ui.label(
                RichText::new(format!("✓ Paired with {mac}."))
                    .size(SIZE_BODY)
                    .color(theme::TEXT),
            );
        }
        PairingState::Failed(words) => problem_line(ui, words),
    }
}

fn problem_line(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(
        RichText::new(text).size(SIZE_BODY).color(theme::PROBLEM),
    ));
}

fn footer(ui: &mut Ui) {
    ui.vertical_centered(|ui| {
        ui.label(
            RichText::new("Needs the free Sill app on your Mac.")
                .size(SIZE_BODY)
                .color(theme::MUTED),
        );
        ui.horizontal_wrapped(|ui| {
            let links = [
                ("Get it", "https://getsill.app/download"),
                ("Support", "https://getsill.app/support"),
                ("Privacy Policy", "https://getsill.app/privacy"),
            ];
            let widths: f32 = links
                .iter()
                .map(|(n, _)| {
                    ui.painter()
                        .layout_no_wrap((*n).into(), FontId::proportional(SIZE_BODY), theme::ACCENT)
                        .size()
                        .x
                        + 8.0
                })
                .sum();
            let total = widths + 2.0 * ui.spacing().item_spacing.x;
            ui.add_space(((ui.available_width() - total) / 2.0).max(0.0));
            for (name, url) in links {
                let b = ui.add(
                    egui::Button::new(RichText::new(name).size(SIZE_BODY).color(theme::ACCENT))
                        .frame(false)
                        .min_size(vec2(0.0, theme::MIN_TARGET)),
                );
                b.widget_info(|| WidgetInfo::labeled(Role::Link, true, name));
                if b.on_hover_text(url).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
            }
        });
    });
}

/// The desktop-computer glyph of a Mac row, drawn from shapes (no asset).
fn desktop_icon(ui: &Ui, r: Rect, color: Color32) {
    let p = ui.painter();
    let screen = Rect::from_min_max(r.min, egui::pos2(r.max.x, r.max.y - 5.0));
    p.rect_stroke(
        screen,
        CornerRadius::same(3),
        Stroke::new(1.5, color),
        StrokeKind::Inside,
    );
    p.line_segment(
        [
            egui::pos2(r.center().x, screen.bottom()),
            egui::pos2(r.center().x, r.max.y - 1.0),
        ],
        Stroke::new(1.5, color),
    );
    p.line_segment(
        [
            egui::pos2(r.center().x - 6.0, r.max.y - 1.0),
            egui::pos2(r.center().x + 6.0, r.max.y - 1.0),
        ],
        Stroke::new(1.5, color),
    );
    let _ = Align2::CENTER_CENTER;
}

/// TEST ONLY: fill `model` for a connect-screen SILL_TEST_MOCK case; false when it is not one.
pub fn mock_case(case: &str, model: &mut AppModel) -> bool {
    use crate::model::Screen;
    let row = |id: &str, name: &str, word: Option<&str>, mac: Option<&str>, busy: bool| MacRow {
        id: id.into(),
        name: name.into(),
        word: word.map(Into::into),
        mac_id: mac.map(Into::into),
        busy,
    };
    let c = &mut model.connect;
    model.screen = Screen::Connect;
    match case {
        "connect-empty" => {
            c.status = "Looking for Macs on this network".into();
            c.nothing_found = true;
        }
        "connect-rows" => {
            c.style = crate::connection_list::Style::List;
            c.status = "Looking for Macs on this network".into();
            c.rows = vec![
                row("saved:S1", "Sample Mac mini", Some("Wi-Fi"), Some("S1"), false),
                row("bonjour:Sample Studio", "Sample Studio", Some("Not paired"), None, true),
                row("saved:S3", "Sample MacBook Pro with a very long name that keeps going past the edge of the row", Some("Remote"), Some("S3"), false),
            ];
        }
        "connect-tiles" => {
            // Tiles default: grouped sections with a stored picture on two tiles.
            c.style = crate::connection_list::Style::Tiles;
            c.status = "Looking for Macs on this network".into();
            c.groups.insert("S1".into(), "Work".into());
            c.groups.insert("S3".into(), "Home".into());
            c.previews
                .insert("S1".into(), sample_preview(64, 40, [0x2C, 0x35, 0x50]));
            c.previews
                .insert("S3".into(), sample_preview(64, 40, [0x50, 0x35, 0x2C]));
            c.rows = vec![
                row(
                    "saved:S1",
                    "Sample Mac mini",
                    Some("Wi-Fi"),
                    Some("S1"),
                    false,
                ),
                row(
                    "bonjour:Sample Studio",
                    "Sample Studio",
                    Some("Not paired"),
                    None,
                    true,
                ),
                row(
                    "saved:S3",
                    "Sample MacBook Pro",
                    Some("Remote"),
                    Some("S3"),
                    false,
                ),
                row("saved:S2", "Sample iMac", Some("Wi-Fi"), Some("S2"), false),
            ];
            // S2 is grouped with S1 (Work) and has no stored picture: the icon fallback.
            c.groups.insert("S2".into(), "Work".into());
        }
        "connect-groups" => {
            // The same rows as a list, grouped: section headers, no pictures.
            c.style = crate::connection_list::Style::List;
            c.status = "Looking for Macs on this network".into();
            c.groups.insert("S1".into(), "Work".into());
            c.groups.insert("S3".into(), "Home".into());
            c.groups.insert("S2".into(), "Work".into());
            c.rows = vec![
                row(
                    "saved:S1",
                    "Sample Mac mini",
                    Some("Wi-Fi"),
                    Some("S1"),
                    false,
                ),
                row(
                    "bonjour:Sample Studio",
                    "Sample Studio",
                    Some("Not paired"),
                    None,
                    true,
                ),
                row(
                    "saved:S3",
                    "Sample MacBook Pro",
                    Some("Remote"),
                    Some("S3"),
                    false,
                ),
                row("saved:S2", "Sample iMac", Some("Wi-Fi"), Some("S2"), false),
            ];
        }
        "connect-card" => {
            c.pairing = PairingState::CodeShown {
                mac: "Sample Studio".into(),
                address: Some("192.168.1.20".into()),
            };
        }
        "connect-pairing" => {
            c.pairing = PairingState::Working("Connecting to Sample Mac mini…".into());
        }
        "connect-failed" => {
            c.pairing = PairingState::Failed(
                "That code didn’t work. Check the code on your Mac. 4 tries left.".into(),
            );
        }
        "connect-public" => {
            c.status = "Looking for Macs on this network".into();
            c.nothing_found = true;
            c.public_network = true;
        }
        _ => return false,
    }
    true
}

/// A sample tile picture: a flat colour with a brighter band, so a tile's preview (or its
/// absence) is visible in the mock screenshot. Nothing here is a real Mac's screen.
fn sample_preview(width: u32, height: u32, base: [u8; 3]) -> Picture {
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let bright = x > width / 2 && y < height / 2;
            let (r, g, b) = if bright {
                (
                    base[0].saturating_add(90),
                    base[1].saturating_add(90),
                    base[2].saturating_add(90),
                )
            } else {
                (base[0], base[1], base[2])
            };
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
    }
    Picture {
        width,
        height,
        rgba: std::sync::Arc::new(rgba),
        generation: 1,
    }
}
