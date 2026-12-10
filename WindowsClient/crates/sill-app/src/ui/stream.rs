//! OWNER: worker U2. The stream screen: video, bar, thumbnails, Apps drawer, the Mac's pointer.
//! iOSClient/StreamScreen.swift (bar 1413-1520, thumbnails 1765-2135, drawer 2169-2326, locked
//! cover 1337-1380, link line 1290-1336), HEVCDisplayView.swift (pointer sprite).
use std::collections::HashMap;
use std::sync::mpsc::Sender;

use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Id, Layout, Pos2, Rect, RichText,
    Role, Sense, Stroke, StrokeKind, TextureHandle, TextureId, TextureOptions, WidgetInfo,
};
use egui_wgpu::wgpu;
use sill_proto::switcher::{StreamSource, WindowAction, WindowInfo};

use super::menus::{self, MenusUi};
use super::settings::SettingsUi;
use super::widgets::{self, Icon};

use crate::input::{self, Cfg, InputState};
use crate::model::Preference;
use crate::model::{
    AppModel, Command, Cover, PairingState, Picture, Screen, VideoFrame, VideoSlot,
};
use crate::theme::{self, BarMetrics};
use crate::tour::{self, TourState};
/// Aa's detents (TextScale.swift): Off, then 0.5× to 1.5× in quarter steps.
const SCALES: [f64; 5] = [0.5, 0.75, 1.0, 1.25, 1.5];
const ROW_H: f32 = 50.0;
/// The panel's size must be steady this long before a viewport goes out (StreamScreen.swift sends
/// it "after layout settles, 0.25 s").
const VIEWPORT_SETTLE: f64 = 0.25;
/// The picture's letterbox is the picture's own black, not chrome.
const LETTERBOX: Color32 = Color32::BLACK;

struct VideoTex {
    texture: wgpu::Texture,
    id: TextureId,
    width: u32,
    height: u32,
    serial: u64,
}

pub struct StreamUi {
    rs: Option<egui_wgpu::RenderState>,
    video: Option<VideoTex>,
    textures: HashMap<String, (u64, TextureHandle)>,
    drawer: bool,
    settings: bool,
    search: String,
    /// Thumbnail order, kept per session (B11); windows not in it follow in the host's order.
    order: Vec<u32>,
    input: InputState,
    last_pass: Option<u64>,
    vp_sent: Option<Size2>,
    vp_candidate: Option<(Size2, f64)>,
    settings_ui: SettingsUi,
    menus: MenusUi,
    /// The Pair This PC overlay over the picture, and its typed code.
    pairing_overlay: bool,
    pairing_code: String,
    /// The tour over the picture, when running, and its cards.
    tour: Option<TourState>,
    tour_steps: Vec<tour::Step>,
    tour_offered: bool,
    /// Ctrl+wheel zoom of this PC's picture: scale and centre offset in points.
    zoom: f32,
    zoom_pan: egui::Vec2,
    /// Aa's scale (None = Off); kept across windows (TextScale: the value stays for the next).
    aa: Option<f64>,
    /// TEST ONLY: SILL_TEST_STREAM_OPEN=settings,drawer,menu,aa opens those at start.
    test_open: Vec<String>,
    drawer_focus: bool,
    /// The picture's size in points, as last laid out.
    panel: Size2,
}

type Size2 = (f32, f32);

impl StreamUi {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // TEST ONLY: the drawer case opens the drawer, since a mock has no one to click Apps.
        let mut test_open: Vec<String> = std::env::var("SILL_TEST_STREAM_OPEN")
            .unwrap_or_default()
            .split(',')
            .map(str::to_string)
            .collect();
        if std::env::var("SILL_TEST_MOCK").is_ok_and(|c| c == "stream-drawer") {
            test_open.push("drawer".into());
        }
        let drawer = test_open.iter().any(|o| o == "drawer");
        StreamUi {
            rs: cc.wgpu_render_state.clone(),
            video: None,
            textures: HashMap::new(),
            drawer,
            settings: test_open.iter().any(|o| o == "settings"),
            search: String::new(),
            order: Vec::new(),
            input: InputState::default(),
            last_pass: None,
            vp_sent: None,
            vp_candidate: None,
            settings_ui: SettingsUi::default(),
            menus: MenusUi::default(),
            pairing_overlay: test_open.iter().any(|o| o == "pairing"),
            pairing_code: String::new(),
            tour: None,
            tour_steps: Vec::new(),
            tour_offered: false,
            zoom: 1.0,
            zoom_pan: egui::Vec2::ZERO,
            aa: None,
            drawer_focus: drawer,
            panel: (0.0, 0.0),
            test_open,
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        _frame: &mut eframe::Frame,
        model: &AppModel,
        tx: &Sender<Command>,
        video: &VideoSlot,
    ) {
        let ctx = ui.ctx().clone();
        let pass = ctx.cumulative_pass_nr();
        if self.last_pass.is_some_and(|p| pass != p && pass != p + 1) {
            // The screen was left and is back: a new session starts with nothing held.
            self.input.reset();
        }
        self.last_pass = Some(pass);

        self.upload(video);
        let thumbs = self.prepare_textures(&ctx, model);
        self.sync_order(&model.stream.windows);
        let m = BarMetrics::for_width(ui.max_rect().width());

        egui::Panel::top("stream-bar")
            .exact_size(m.height)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::BAR)
                    .inner_margin(egui::Margin::symmetric(m.padding as i8, 0)),
            )
            .show(ui, |ui| self.bar(ui, &m, model, tx, &thumbs));

        // Below the bar: the picture, and over it (not beside it, so the viewport the Mac is told
        // never changes) the Apps drawer and the Settings panel, as on iOS.
        let rest = ui.available_rect_before_wrap();
        self.overlays(&ctx, rest, &m, model, tx);

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(LETTERBOX))
            .show(ui, |ui| self.picture(ui, model, tx));
    }

    fn overlays(
        &mut self,
        ctx: &egui::Context,
        rest: Rect,
        m: &BarMetrics,
        model: &AppModel,
        tx: &Sender<Command>,
    ) {
        if self.drawer {
            // The dimmed backdrop: a click on it closes the drawer and never reaches the Mac.
            egui::Area::new(Id::unique("drawer-backdrop"))
                .order(egui::Order::Middle)
                .fixed_pos(rest.min)
                .show(ctx, |ui| {
                    let (r, resp) = ui.allocate_exact_size(rest.size(), Sense::click());
                    ui.painter()
                        .rect_filled(r, 0, Color32::from_black_alpha(110));
                    if resp.clicked() {
                        self.drawer = false;
                    }
                });
            egui::Area::new(Id::unique("drawer"))
                .order(egui::Order::Foreground)
                .fixed_pos(pos2(rest.left() + 12.0, rest.top() + 10.0))
                .show(ctx, |ui| {
                    widgets::panel_frame().show(ui, |ui| {
                        ui.set_width((m.drawer_w - 28.0).min(rest.width() - 52.0).max(200.0));
                        ui.set_height(rest.height() - 34.0);
                        self.drawer_ui(ui, model, tx);
                    });
                });
        }
        if self.settings {
            let mut keep = true;
            egui::Area::new(Id::unique("settings"))
                .order(egui::Order::Foreground)
                .fixed_pos(pos2(
                    (rest.right() - m.settings_w - 12.0).max(rest.left() + 12.0),
                    rest.top() + 10.0,
                ))
                .show(ctx, |ui| {
                    widgets::panel_frame().show(ui, |ui| {
                        ui.set_width((m.settings_w - 28.0).min(rest.width() - 52.0).max(200.0));
                        ui.set_height(rest.height() - 34.0);
                        keep = self.settings_ui.show(ui, model, tx);
                    });
                });
            if !keep {
                self.settings = false;
            }
        }
        if std::mem::take(&mut self.settings_ui.want_pair) {
            self.settings = false;
            self.drawer = false;
            self.pairing_overlay = true;
            self.pairing_code.clear();
            let _ = tx.send(Command::PairThisPc);
        }
        if self.pairing_overlay {
            self.pairing_overlay_ui(ctx, rest, model, tx);
        }
        if std::mem::take(&mut self.settings_ui.want_tour) {
            self.settings = false;
            self.drawer = false;
            self.start_tour(model);
        }
        // First run: the tour once, when the stream first shows (TourPolicy's memory).
        if !self.tour_offered
            && model.prefs.tour_version < tour::VERSION
            && model.stream.active.is_some()
        {
            self.tour_offered = true;
            self.start_tour(model);
        }
        if self.tour.is_some() {
            self.tour_overlay_ui(ctx, rest, tx);
        }
    }

    fn start_tour(&mut self, model: &AppModel) {
        self.tour_steps = tour::steps(
            &model.stream.mac_name,
            tour::Features {
                files: model.stream.mac_files.unwrap_or(0) >= 1,
                menus: menus::available(model),
                gestures: model.stream.mac_gestures,
            },
        );
        self.tour = TourState::new(self.tour_steps.len());
    }

    fn end_tour(&mut self, tx: &Sender<Command>) {
        self.tour = None;
        let _ = tx.send(Command::SetPreference(Preference::TourSeen(tour::VERSION)));
    }

    /// The tour card (TourOverlay.swift): dim, one card, Back / Skip / Next (Done on
    /// the last), Esc skips. Input to the Mac pauses while it is up.
    fn tour_overlay_ui(&mut self, ctx: &egui::Context, rest: Rect, tx: &Sender<Command>) {
        let Some(state) = self.tour else { return };
        let Some(step) = self.tour_steps.get(state.index).cloned() else {
            self.end_tour(tx);
            return;
        };
        egui::Area::new(Id::unique("tour-backdrop"))
            .order(egui::Order::Foreground)
            .fixed_pos(rest.min)
            .show(ctx, |ui| {
                let (r, _) = ui.allocate_exact_size(rest.size(), Sense::click());
                ui.painter()
                    .rect_filled(r, 0, Color32::from_black_alpha(170));
            });
        let width = 460.0_f32.min(rest.width() - 32.0).max(300.0);
        let mut action: Option<&str> = None;
        egui::Area::new(Id::unique("tour-card"))
            .order(egui::Order::Tooltip)
            .fixed_pos(pos2(rest.center().x - width / 2.0, rest.bottom() - 300.0))
            .show(ctx, |ui| {
                widgets::panel_frame().show(ui, |ui| {
                    ui.set_width(width - 28.0);
                    ui.label(
                        RichText::new(&step.title)
                            .size(17.0)
                            .strong()
                            .color(theme::TEXT),
                    );
                    if let Some(sub) = &step.subtitle {
                        ui.label(
                            RichText::new(sub)
                                .size(theme::TEXT_SMALL)
                                .color(theme::MUTED),
                        );
                    }
                    ui.add_space(theme::GAP);
                    for row in &step.rows {
                        ui.label(
                            RichText::new(format!("•  {row}"))
                                .size(theme::TEXT_ROW)
                                .color(theme::TEXT),
                        );
                        ui.add_space(4.0);
                    }
                    ui.add_space(theme::GAP);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(state.progress())
                                .size(theme::TEXT_SMALL)
                                .color(theme::MUTED),
                        );
                        if state.index > 0 && ui.button("Back").clicked() {
                            action = Some("back");
                        }
                        if ui.button("Skip").clicked() {
                            action = Some("skip");
                        }
                        let label = if state.is_last() { "Done" } else { "Next" };
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(label).strong().color(Color32::BLACK),
                                )
                                .fill(theme::ACCENT)
                                .min_size(vec2(88.0, 36.0)),
                            )
                            .clicked()
                        {
                            action = Some("next");
                        }
                    });
                });
            });
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            action = Some("skip");
        }
        match action {
            Some("back") => self.tour = Some(state.back()),
            Some("skip") => self.end_tour(tx),
            Some("next") => match state.next() {
                Some(t) => self.tour = Some(t),
                None => self.end_tour(tx),
            },
            _ => {}
        }
    }

    /// Pair This PC… over the stream (PairingOverlay.swift, typed path only — a PC has
    /// no scanner): the Mac shows its code (kind 21, sent when this opened), the code
    /// is typed here, and the stream goes on underneath. Input to the Mac pauses.
    fn pairing_overlay_ui(
        &mut self,
        ctx: &egui::Context,
        rest: Rect,
        model: &AppModel,
        tx: &Sender<Command>,
    ) {
        let mac = if model.stream.mac_name.is_empty() {
            "your Mac".to_string()
        } else {
            model.stream.mac_name.clone()
        };
        egui::Area::new(Id::unique("pairing-backdrop"))
            .order(egui::Order::Foreground)
            .fixed_pos(rest.min)
            .show(ctx, |ui| {
                let (r, _) = ui.allocate_exact_size(rest.size(), Sense::click());
                ui.painter()
                    .rect_filled(r, 0, Color32::from_black_alpha(215));
            });
        let width = 420.0_f32.min(rest.width() - 32.0).max(280.0);
        let mut close = false;
        egui::Area::new(Id::unique("pairing-overlay"))
            .order(egui::Order::Tooltip)
            .fixed_pos(pos2(
                rest.center().x - width / 2.0,
                rest.top() + (rest.height() * 0.22),
            ))
            .show(ctx, |ui| {
                widgets::panel_frame().show(ui, |ui| {
                    ui.set_width(width - 28.0);
                    ui.label(
                        RichText::new(format!("Enter the Code from {mac}"))
                            .size(17.0)
                            .strong()
                            .color(theme::TEXT),
                    );
                    let line = match &model.stream.pairing {
                        PairingState::CodeShown { .. } => {
                            format!("{mac} is showing a code now. Type it here.")
                        }
                        PairingState::Working(w) => w.clone(),
                        PairingState::Paired { mac } => format!("Paired with {mac}."),
                        PairingState::Failed(w) => w.clone(),
                        PairingState::Idle => {
                            format!("Asking {mac} to show its code…")
                        }
                    };
                    ui.label(
                        RichText::new(line)
                            .size(theme::TEXT_SMALL)
                            .color(theme::MUTED),
                    );
                    ui.add_space(theme::GAP);
                    let working = matches!(model.stream.pairing, PairingState::Working(_));
                    let paired = matches!(model.stream.pairing, PairingState::Paired { .. });
                    if !paired {
                        let label = ui.label(
                            RichText::new("Code")
                                .size(theme::TEXT_SMALL)
                                .color(theme::MUTED),
                        );
                        let field = ui.add_enabled(
                            !working,
                            egui::TextEdit::singleline(&mut self.pairing_code)
                                .hint_text("0000 0000 0000")
                                .font(egui::TextStyle::Monospace)
                                .desired_width(f32::INFINITY)
                                .margin(vec2(10.0, 8.0)),
                        );
                        field.clone().labelled_by(label.id);
                        field.request_focus();
                        if field.changed() {
                            let digits: String = self
                                .pairing_code
                                .chars()
                                .filter(|c| c.is_ascii_digit())
                                .take(sill_net::damm::LENGTH)
                                .collect();
                            self.pairing_code = sill_net::damm::grouped(&digits);
                        }
                        let checked = sill_net::damm::check(&self.pairing_code);
                        if matches!(checked, Err(sill_net::damm::Problem::Typo)) {
                            ui.label(
                                RichText::new("That code has a typo. Check it against your Mac.")
                                    .size(theme::TEXT_SMALL)
                                    .color(theme::WARN),
                            );
                        }
                        ui.add_space(theme::GAP);
                        ui.horizontal(|ui| {
                            let ready = checked.is_ok() && !working;
                            if ui
                                .add_enabled(
                                    ready,
                                    egui::Button::new(
                                        RichText::new("Pair").strong().color(Color32::BLACK),
                                    )
                                    .fill(theme::ACCENT)
                                    .min_size(vec2(96.0, 40.0)),
                                )
                                .clicked()
                            {
                                if let Ok(code) = checked {
                                    let _ = tx.send(Command::PairThisPcWithCode { code });
                                }
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    } else if ui.button("Done").clicked() {
                        close = true;
                    }
                });
            });
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            close = true;
        }
        if close {
            self.pairing_overlay = false;
            self.pairing_code.clear();
            let _ = tx.send(Command::CancelPairThisPc);
        }
    }

    // ---- video ---------------------------------------------------------------------------

    /// Copies the newest decoded frame to the GPU texture, only when its serial changed.
    fn upload(&mut self, video: &VideoSlot) {
        let Some(rs) = &self.rs else { return };
        let Ok(guard) = video.lock() else { return };
        let Some(f) = guard.as_ref() else { return };
        if f.width == 0 || f.height == 0 {
            return;
        }
        if let Some(t) = &self.video {
            if t.serial == f.serial && t.width == f.width && t.height == f.height {
                return;
            }
        }
        let recreate = !self
            .video
            .as_ref()
            .is_some_and(|t| t.width == f.width && t.height == f.height);
        if recreate {
            if let Some(old) = self.video.take() {
                rs.renderer.write().free_texture(&old.id);
                old.texture.destroy();
            }
            let texture = rs.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("sill-video"),
                size: wgpu::Extent3d {
                    width: f.width,
                    height: f.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                // The decoder gives sRGB-encoded BGRA, and egui samples every texture as gamma space
                // (its shader does the sRGB work). An Srgb view would decode it a second time and
                // draw the whole picture too dark.
                format: wgpu::TextureFormat::Bgra8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let id = rs.renderer.write().register_native_texture(
                &rs.device,
                &view,
                wgpu::FilterMode::Linear,
            );
            self.video = Some(VideoTex {
                texture,
                id,
                width: f.width,
                height: f.height,
                serial: 0,
            });
        }
        let Some(t) = self.video.as_mut() else { return };
        write_frame(&rs.queue, &t.texture, f);
        t.serial = f.serial;
    }

    fn picture(&mut self, ui: &mut egui::Ui, model: &AppModel, tx: &Sender<Command>) {
        let ctx = ui.ctx().clone();
        let panel = ui.max_rect();
        let now = ctx.input(|i| i.time);
        let (fw, fh) = self.video.as_ref().map_or((0, 0), |t| (t.width, t.height));
        let base_vrect = input::video_rect(panel, fw, fh);
        // Ctrl+wheel zooms this PC's picture about the pointer (egui reports it as a
        // zoom delta); the wheel itself does not reach the Mac while Ctrl is held.
        let zoom_delta = ctx.input(|i| i.zoom_delta());
        if zoom_delta != 1.0 && !self.pairing_overlay && self.tour.is_none() {
            if let Some(p) = ctx.pointer_hover_pos().filter(|p| panel.contains(*p)) {
                let cur = zoomed_rect(base_vrect, self.zoom, self.zoom_pan);
                let frac = egui::vec2(
                    (p.x - cur.left()) / cur.width().max(1.0),
                    (p.y - cur.top()) / cur.height().max(1.0),
                );
                self.zoom = (self.zoom * zoom_delta).clamp(1.0, 4.0);
                if self.zoom <= 1.0 {
                    self.zoom_pan = egui::Vec2::ZERO;
                } else {
                    let size = base_vrect.size() * self.zoom;
                    let centre = pos2(p.x - (frac.x - 0.5) * size.x, p.y - (frac.y - 0.5) * size.y);
                    self.zoom_pan = clamp_pan(base_vrect, centre - base_vrect.center(), self.zoom);
                }
            }
        }
        let vrect = zoomed_rect(base_vrect, self.zoom, self.zoom_pan);

        self.viewport(&ctx, panel, now, tx);

        // The picture is one focusable surface: it keeps the keyboard unless a text field has it.
        let id = Id::unique("sill-stream-picture");
        let resp = ui.interact(panel, id, Sense::click_and_drag());
        let mut picture_label = format!(
            "Mac screen{}. Keys and clicks go to the Mac. Tab moves to Sill’s controls.",
            if model.stream.mac_name.is_empty() {
                String::new()
            } else {
                format!(" of {}", model.stream.mac_name)
            }
        );
        if let Some(cover) = &model.stream.cover {
            picture_label.push_str(&format!(" {}", cover.title));
            if let Some(d) = &cover.detail {
                picture_label.push_str(&format!(" {d}"));
            }
        }
        if let Some(line) = &model.stream.reconnecting {
            picture_label.push_str(&format!(" {line}"));
        }
        resp.widget_info(|| WidgetInfo::labeled(Role::Image, true, &picture_label));
        // The picture takes the keyboard when nothing has it, or when it is clicked;
        // it never steals it back (W-28: Tab must reach the bar and the overlays).
        // Arrows and Escape stay the Mac's while the picture has focus; Tab does not.
        let typing = ctx.text_edit_focused();
        if !typing && (resp.clicked() || ctx.memory(|m| m.focused().is_none())) {
            ctx.memory_mut(|m| {
                m.request_focus(id);
                m.set_focus_lock_filter(
                    id,
                    egui::EventFilter {
                        tab: false,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                );
            });
        }
        if resp.has_focus() && !typing {
            ui.painter().rect_stroke(
                panel.shrink(1.0),
                CornerRadius::ZERO,
                Stroke::new(2.0, theme::ACCENT),
                StrokeKind::Inside,
            );
        }
        let keys_active = !typing && ctx.memory(|m| m.has_focus(id));

        let hover = ctx.pointer_hover_pos();
        let pointer_over = hover.is_some_and(|p| {
            vrect.contains(p) && ctx.layer_id_at(p) == Some(ui.layer_id()) && panel.contains(p)
        });

        // Files dropped on the picture go to the Mac, where they landed.
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if !dropped.is_empty() {
            let drop = hover.filter(|p| vrect.contains(*p)).map(|p| {
                (
                    ((p.x - vrect.left()) / vrect.width().max(1.0)) as f64,
                    ((p.y - vrect.top()) / vrect.height().max(1.0)) as f64,
                )
            });
            let _ = tx.send(Command::SendFiles {
                paths: dropped,
                drop,
            });
        }
        let hovering_files = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let events: Vec<egui::Event> = ctx
            .input(|i| i.events.clone())
            .into_iter()
            .filter(|e| !matches!(e, egui::Event::MouseWheel { modifiers, .. } if modifiers.ctrl))
            .collect();
        let mods = ctx.input(|i| i.modifiers);
        let out = if self.pairing_overlay || self.tour.is_some() {
            Vec::new() // the overlay holds the keyboard and pointer; the Mac waits
        } else {
            self.input.process(&input::Frame {
                events: &events,
                mods,
                now,
                video: vrect,
                pointer_over,
                keys_active,
                panel_open: self.settings,
                cfg: Cfg {
                    key_repeat: model.stream.mac_key_repeat,
                    windows_key_is_command: model.prefs.windows_key_is_command,
                },
            })
        };
        for e in out {
            let _ = tx.send(Command::Input(e));
        }
        if self.input.gliding() {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        } else if self.input.gesture_open() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        if keys_active {
            // Lets Windows' IME compose over the picture; the committed text is sent as text.
            let cursor = Rect::from_min_size(vrect.left_bottom(), vec2(1.0, 16.0));
            ctx.output_mut(|o| {
                o.ime = Some(egui::output::IMEOutput {
                    purpose: egui::IMEPurpose::Normal,
                    rect: panel,
                    cursor_rect: cursor,
                    should_interrupt_composition: false,
                });
            });
        }

        let painter = ui.painter_at(panel);
        painter.rect_filled(panel, 0, LETTERBOX);
        if let Some(t) = &self.video {
            painter.image(
                t.id,
                vrect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }

        // The Mac's pointer. This PC's own pointer is hidden over the picture and the Mac's shape
        // is drawn at it instead (egui cannot swap the OS cursor's image), so what shows is the
        // Mac's cursor; while the Mac moves it (kind 26) it is drawn where the Mac says.
        let c = &model.stream.cursor;
        let at = if let Some((fx, fy)) = c.mac_position.filter(|_| !pointer_over) {
            Some(pos2(
                vrect.left() + fx as f32 * vrect.width(),
                vrect.top() + fy as f32 * vrect.height(),
            ))
        } else if pointer_over {
            ctx.set_cursor_icon(egui::CursorIcon::None);
            hover
        } else {
            None
        };
        if let (Some(p), true) = (at, vrect.width() > 0.0) {
            let tex = c.shape.as_ref().and_then(|pic| {
                self.textures
                    .get("cursor")
                    .filter(|(g, _)| *g == pic.generation)
            });
            match (tex, &c.shape) {
                (Some((_, h)), Some(_)) => {
                    let min = p - vec2(c.hotspot.0, c.hotspot.1);
                    let r = Rect::from_min_size(min, vec2(c.size.0, c.size.1));
                    painter.image(
                        h.id(),
                        r,
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                _ => draw_arrow(&painter, p),
            }
        }

        // The cover (S06): only while another user is on the Mac, then "Unlocking…". A Mac whose
        // own screen is locked has none: its lock screen streams and the password is typed here.
        if let Some(cover) = &model.stream.cover {
            painter.rect_filled(panel, 0, Color32::from_black_alpha(190));
            let mid = panel.center();
            let h = painter.text(
                mid - vec2(0.0, if cover.detail.is_some() { 14.0 } else { 0.0 }),
                Align2::CENTER_CENTER,
                &cover.title,
                FontId::proportional(20.0),
                theme::TEXT,
            );
            if let Some(d) = &cover.detail {
                painter.text(
                    pos2(mid.x, h.bottom() + 16.0),
                    Align2::CENTER_CENTER,
                    d,
                    FontId::proportional(14.0),
                    theme::MUTED,
                );
            }
        }
        if hovering_files {
            painter.rect_filled(panel, 0, Color32::from_black_alpha(120));
            painter.rect_stroke(
                panel.shrink(12.0),
                CornerRadius::same(16),
                Stroke::new(2.0, theme::ACCENT),
                StrokeKind::Inside,
            );
            painter.text(
                panel.center(),
                Align2::CENTER_CENTER,
                format!("Drop to send to {}", model.stream.mac_name),
                FontId::proportional(20.0),
                theme::TEXT,
            );
        }
        if let Some(chip) = &model.stream.files_chip {
            files_chip(ui, panel, chip, tx);
        }
        if let Some(line) = &model.stream.link_line {
            capsule(
                &painter,
                Align2::CENTER_BOTTOM,
                panel.center_bottom() - vec2(0.0, 16.0),
                line,
                theme::TEXT,
            );
        }
        if let Some(line) = &model.stream.reconnecting {
            capsule(
                &painter,
                Align2::CENTER_TOP,
                panel.center_top() + vec2(0.0, 16.0),
                line,
                theme::TEXT,
            );
        }
        if self.video.is_none()
            && model.stream.cover.is_none()
            && model.stream.reconnecting.is_none()
        {
            painter.text(
                panel.center(),
                Align2::CENTER_CENTER,
                "Waiting for the first picture…",
                FontId::proportional(14.0),
                theme::MUTED,
            );
        }
    }

    fn viewport(&mut self, ctx: &egui::Context, panel: Rect, now: f64, tx: &Sender<Command>) {
        let size = (panel.width(), panel.height());
        self.panel = size;
        if size.0 < 16.0 || size.1 < 16.0 {
            return;
        }
        let same = |a: Size2, b: Size2| (a.0 - b.0).abs() < 1.0 && (a.1 - b.1).abs() < 1.0;
        match self.vp_candidate {
            Some((c, _)) if same(c, size) => {}
            _ => self.vp_candidate = Some((size, now)),
        }
        let Some((cand, since)) = self.vp_candidate else {
            return;
        };
        if self.vp_sent.is_some_and(|s| same(s, cand)) {
            return;
        }
        if self.vp_sent.is_none() || now - since >= VIEWPORT_SETTLE {
            self.vp_sent = Some(cand);
            let _ = tx.send(Command::Viewport {
                width: cand.0 as f64,
                height: cand.1 as f64,
                scale: self.aa,
            });
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    // ---- textures ------------------------------------------------------------------------

    fn picture_texture(
        &mut self,
        ctx: &egui::Context,
        key: String,
        pic: &Picture,
    ) -> TextureHandle {
        if let Some((g, h)) = self.textures.get(&key) {
            if *g == pic.generation {
                return h.clone();
            }
        }
        let img = egui::ColorImage::from_rgba_unmultiplied(
            [pic.width as usize, pic.height as usize],
            &pic.rgba,
        );
        let h = ctx.load_texture(key.clone(), img, TextureOptions::LINEAR);
        self.textures.insert(key, (pic.generation, h.clone()));
        h
    }

    /// Thumbnails by window id and icons by bundle ID, as textures; also keeps the cursor's.
    fn prepare_textures(&mut self, ctx: &egui::Context, model: &AppModel) -> Textures {
        let mut t = Textures::default();
        let mut keep = vec!["cursor".to_string()];
        for (id, pic) in &model.stream.thumbnails {
            let k = format!("t:{id}");
            t.thumbs
                .insert(*id, self.picture_texture(ctx, k.clone(), pic));
            keep.push(k);
        }
        for (b, pic) in &model.stream.icons {
            let k = format!("i:{b}");
            t.icons
                .insert(b.clone(), self.picture_texture(ctx, k.clone(), pic));
            keep.push(k);
        }
        if let Some(pic) = &model.stream.cursor.shape {
            let _ = self.picture_texture(ctx, "cursor".into(), pic);
        }
        self.textures.retain(|k, _| keep.contains(k));
        t
    }

    fn sync_order(&mut self, windows: &[WindowInfo]) {
        self.order.retain(|id| windows.iter().any(|w| w.id == *id));
        for w in windows {
            if !self.order.contains(&w.id) {
                self.order.push(w.id);
            }
        }
    }

    // ---- bar -----------------------------------------------------------------------------

    fn bar(
        &mut self,
        ui: &mut egui::Ui,
        m: &BarMetrics,
        model: &AppModel,
        tx: &Sender<Command>,
        tex: &Textures,
    ) {
        let s = &model.stream;
        let has_menus = menus::available(model);
        let has_files = s.mac_files.unwrap_or(0) >= 1;
        let right =
            3 + usize::from(has_menus) + usize::from(s.mac_gestures) + usize::from(has_files);
        ui.spacing_mut().item_spacing.x = m.gap;
        ui.horizontal_centered(|ui| {
            if widgets::bar_button(
                ui,
                m,
                Some(Icon::Search),
                "Apps",
                self.drawer,
                true,
                "Open or close the app list",
            )
            .clicked()
            {
                self.settings = false;
                self.drawer = !self.drawer;
                self.drawer_focus = self.drawer;
            }
            let strip_w = (ui.available_width() - right as f32 * (m.button_w + m.gap)).max(0.0);
            ui.allocate_ui_with_layout(
                vec2(strip_w, m.height),
                Layout::left_to_right(Align::Center),
                |ui| {
                    egui::ScrollArea::horizontal()
                        .id_salt("thumbs")
                        .auto_shrink([false, false])
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(ui, |ui| {
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = m.thumb_spacing;
                                self.thumbnails(ui, m, model, tx, tex);
                            });
                        });
                },
            );
            if has_menus {
                let r = widgets::bar_button(
                    ui,
                    m,
                    Some(Icon::Menu),
                    "Menus",
                    false,
                    true,
                    &format!("{}’s menus", s.mac_name),
                );
                if r.clicked() {
                    self.drawer = false;
                    self.settings = false;
                }
                let file = self.test_open.iter().any(|o| o == "menufile");
                self.popup(ui, &r, "menu", |this, ui| {
                    if file {
                        this.menus.submenu(ui, "1", "File", model, tx);
                    } else {
                        this.menus.tree(ui, model, tx);
                    }
                });
            }
            if s.mac_gestures {
                let r = widgets::bar_button(
                    ui,
                    m,
                    Some(Icon::Command),
                    "Mac",
                    false,
                    true,
                    "Mac actions: Mission Control, Spaces…",
                );
                if r.clicked() {
                    self.drawer = false;
                    self.settings = false;
                }
                self.popup(ui, &r, "mac", |_, ui| gesture_menu(ui, tx));
            }
            if has_files {
                let r = widgets::bar_button(
                    ui,
                    m,
                    Some(Icon::Folder),
                    "Files",
                    model.stream.files_chip.as_ref().is_some_and(|c| c.active),
                    true,
                    &format!("Send files to {}, or get files from it", s.mac_name),
                );
                if r.clicked() {
                    self.drawer = false;
                    self.settings = false;
                }
                self.popup(ui, &r, "files", |_, ui| files_menu(ui, model, tx));
            }
            self.aa_button(ui, m, model, tx);
            let desktop = matches!(s.active, Some(StreamSource::Desktop));
            let face = widgets::desktop_face(
                s.desktop_displays,
                s.desktop_display,
                &s.desktop_display_names,
                desktop,
            );
            let hint = match &face.value {
                Some(v) => format!("{} · {}", face.hint, v),
                None => face.hint.clone(),
            };
            let r = widgets::bar_button(
                ui,
                m,
                Some(Icon::Desktop),
                &face.label,
                desktop,
                true,
                &hint,
            );
            widgets::draw_desktop_stops(ui.painter(), r.rect, &face, 4.0);
            if r.clicked() {
                self.drawer = false;
                self.settings = false;
                let _ = tx.send(if face.steps {
                    Command::NextDisplay
                } else {
                    Command::Pick(StreamSource::Desktop)
                });
            }
            let hint = format!("Settings for {}", s.mac_name);
            if widgets::bar_button(
                ui,
                m,
                Some(Icon::Gear),
                "Settings",
                self.settings,
                true,
                &hint,
            )
            .clicked()
            {
                self.drawer = false;
                self.settings = !self.settings;
            }
        });
        let r = ui.max_rect();
        ui.painter().line_segment(
            [r.left_bottom(), r.right_bottom()],
            Stroke::new(1.0, Color32::from_black_alpha(160)),
        );
    }

    /// A menu popup under a bar button; TEST ONLY: opened at start when SILL_TEST_STREAM_OPEN says.
    fn popup(
        &mut self,
        ui: &egui::Ui,
        resp: &egui::Response,
        name: &str,
        content: impl FnOnce(&mut Self, &mut egui::Ui),
    ) {
        let mut p = egui::Popup::menu(resp);
        if let Some(at) = self
            .test_open
            .iter()
            .position(|o| o == name || (name == "menu" && o == "menufile"))
        {
            if ui.ctx().cumulative_pass_nr() < 4 {
                p = p.open_memory(Some(egui::SetOpenCommand::Bool(true)));
            } else if self.test_open[at] == name {
                self.test_open.remove(at);
            }
        }
        p.show(|ui| {
            // A menu's rows are 30 pt, not the 44 pt a settings row uses.
            ui.spacing_mut().interact_size.y = 30.0;
            ui.set_min_width(120.0);
            content(self, ui)
        });
    }

    /// Aa (B04): usable only while a window streams; the value stays for the next window.
    fn aa_button(
        &mut self,
        ui: &mut egui::Ui,
        m: &BarMetrics,
        model: &AppModel,
        tx: &Sender<Command>,
    ) {
        let usable = aa_selectable(model.stream.active);
        let offered = aa_offers_off(model);
        let label = aa_title(self.aa, offered);
        let hint = if usable {
            "Text size"
        } else {
            "Text size, available for a window"
        };
        let r = widgets::bar_text_button(ui, m, "Aa", &label, false, usable, hint);
        if !usable {
            return;
        }
        if r.clicked() {
            self.drawer = false;
            self.settings = false;
        }
        let mut chosen: Option<Option<f64>> = None;
        let cur = self.aa;
        self.popup(ui, &r, "aa", |_, ui| {
            for d in aa_detents(offered) {
                if ui
                    .selectable_label(cur == d, aa_title(d, offered))
                    .clicked()
                {
                    chosen = Some(d);
                    ui.close();
                }
            }
        });
        if let Some(d) = chosen {
            self.aa = d;
            let (w, h) = self.panel;
            if w > 0.0 {
                self.vp_sent = Some((w, h));
                let _ = tx.send(Command::Viewport {
                    width: w as f64,
                    height: h as f64,
                    scale: d,
                });
            }
        }
    }

    fn thumbnails(
        &mut self,
        ui: &mut egui::Ui,
        m: &BarMetrics,
        model: &AppModel,
        tx: &Sender<Command>,
        tex: &Textures,
    ) {
        let s = &model.stream;
        let mut rects: Vec<(u32, Rect)> = Vec::new();
        let mut dropped: Option<(u32, Pos2)> = None;
        let order = self.order.clone();
        // The active halo and the badge reach 5–6 pt outside a thumbnail; keep them unclipped.
        ui.add_space(6.0);
        for id in order {
            let Some(w) = s.windows.iter().find(|w| w.id == id) else {
                continue;
            };
            let (rect, resp) =
                ui.allocate_exact_size(vec2(m.thumb_w, m.thumb_h), Sense::click_and_drag());
            rects.push((id, rect));
            let active = matches!(s.active, Some(StreamSource::Window(a)) if a == id);
            let label = format!(
                "{} window: {}{}",
                w.app_name,
                w.title,
                if active { ", showing now" } else { "" }
            );
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
            let pic = s
                .thumbnails
                .get(&id)
                .and_then(|p| tex.thumbs.get(&id).map(|h| (h, p.width, p.height)));
            widgets::thumbnail(
                ui,
                rect,
                m,
                w,
                pic,
                tex.icons.get(&w.bundle_id),
                active,
                resp.hovered() || resp.dragged(),
            );
            if resp.has_focus() {
                widgets::focus_ring(ui.painter(), rect, m.thumb_radius);
            }
            let resp = resp.on_hover_text(format!("{} — {}", w.title, w.app_name));
            if resp.clicked() {
                self.drawer = false;
                self.settings = false;
                let _ = tx.send(Command::Pick(StreamSource::Window(id)));
            }
            if resp.drag_stopped() {
                if let Some(p) = ui.ctx().pointer_interact_pos() {
                    dropped = Some((id, p));
                }
            }
            // B10: the Mac's three lights, from a right click.
            resp.context_menu(|ui| {
                for (name, action) in [
                    ("Close", WindowAction::Close),
                    ("Minimize", WindowAction::Minimize),
                    ("Full Screen", WindowAction::FullScreen),
                ] {
                    if ui.button(name).clicked() {
                        let _ = tx.send(Command::WindowCommand {
                            window_id: id,
                            action,
                        });
                        ui.close();
                    }
                }
            });
        }
        ui.add_space(6.0);
        if let Some((id, p)) = dropped {
            if let Some(from) = self.order.iter().position(|x| *x == id) {
                let target = rects
                    .iter()
                    .filter(|(i, _)| *i != id)
                    .position(|(_, r)| p.x < r.center().x)
                    .unwrap_or(rects.len().saturating_sub(1));
                let item = self.order.remove(from);
                self.order.insert(target.min(self.order.len()), item);
            }
        }
    }

    // ---- drawer --------------------------------------------------------------------------

    fn drawer_ui(&mut self, ui: &mut egui::Ui, model: &AppModel, tx: &Sender<Command>) {
        let s = &model.stream;
        let mut field = None;
        egui::Frame::new()
            .fill(theme::CONTROL)
            .corner_radius(egui::CornerRadius::same(10))
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    widgets::draw_icon(
                        ui.painter(),
                        Rect::from_center_size(
                            pos2(ui.cursor().left() + 8.0, ui.cursor().center().y),
                            vec2(16.0, 16.0),
                        ),
                        Icon::Search,
                        theme::MUTED,
                    );
                    ui.add_space(24.0);
                    let search = egui::TextEdit::singleline(&mut self.search)
                        .id(Id::unique("drawer-search"))
                        .hint_text(format!("Search apps on {}", s.mac_name))
                        .desired_width(f32::INFINITY)
                        .frame(egui::Frame::NONE);
                    field = Some(ui.add(search));
                });
            });
        if let Some(field) = field {
            if std::mem::take(&mut self.drawer_focus) {
                field.request_focus();
            }
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.drawer = false;
        }
        ui.add_space(theme::GAP);

        if let Some(words) = &s.locked {
            ui.label(RichText::new(words).size(13.0).color(theme::MUTED));
            return;
        }
        let q = self.search.trim().to_lowercase();
        let hit = |name: &str| q.is_empty() || name.to_lowercase().contains(&q);

        // Open now: apps with windows, in the host's order.
        let mut open: Vec<(String, String, Vec<u32>)> = Vec::new();
        for w in &s.windows {
            match open.iter_mut().find(|(b, _, _)| *b == w.bundle_id) {
                Some((_, _, ids)) => ids.push(w.id),
                None => open.push((w.bundle_id.clone(), w.app_name.clone(), vec![w.id])),
            }
        }
        let active_id = match s.active {
            Some(StreamSource::Window(i)) => Some(i),
            _ => None,
        };
        let icons: HashMap<String, TextureHandle> = self
            .textures
            .iter()
            .filter_map(|(k, (_, h))| k.strip_prefix("i:").map(|b| (b.to_string(), h.clone())))
            .collect();
        let mut picked: Option<Command> = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let open: Vec<_> = open.into_iter().filter(|(_, n, _)| hit(n)).collect();
                if !open.is_empty() {
                    section(ui, "Open now");
                    for (bundle, name, ids) in &open {
                        let active = active_id.is_some_and(|a| ids.contains(&a));
                        let sub = if ids.len() == 1 {
                            "1 window".to_string()
                        } else {
                            format!("{} windows", ids.len())
                        };
                        if app_row(ui, name, Some(&sub), icons.get(bundle), active).clicked() {
                            // Another tap on the app shows its next window (StreamScreen.swift 2297).
                            let next =
                                match active_id.and_then(|a| ids.iter().position(|i| *i == a)) {
                                    Some(p) => ids[(p + 1) % ids.len()],
                                    None => ids[0],
                                };
                            picked = Some(Command::Pick(StreamSource::Window(next)));
                        }
                    }
                    ui.add_space(theme::GAP);
                }
                let mut all: Vec<_> = s.apps.iter().filter(|a| hit(&a.name)).collect();
                all.sort_by_key(|a| a.name.to_lowercase());
                if !all.is_empty() {
                    section(ui, "All apps");
                    for a in all {
                        if app_row(ui, &a.name, None, icons.get(&a.bundle_id), false).clicked() {
                            picked = Some(Command::Launch(a.bundle_id.clone()));
                        }
                    }
                }
                if !q.is_empty()
                    && !s.apps.iter().any(|a| hit(&a.name))
                    && !s.windows.iter().any(|w| hit(&w.app_name))
                {
                    ui.label(
                        RichText::new("No apps match.")
                            .size(13.0)
                            .color(theme::MUTED),
                    );
                }
            });
        if let Some(c) = picked {
            let _ = tx.send(c);
            self.drawer = false;
        }
    }
}

#[derive(Default)]
struct Textures {
    thumbs: HashMap<u32, TextureHandle>,
    icons: HashMap<String, TextureHandle>,
}

fn write_frame(queue: &wgpu::Queue, texture: &wgpu::Texture, f: &VideoFrame) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &f.bgra,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(f.stride),
            rows_per_image: Some(f.height),
        },
        wgpu::Extent3d {
            width: f.width,
            height: f.height,
            depth_or_array_layers: 1,
        },
    );
}

/// The picture's rect at a Ctrl+wheel zoom: scaled about its centre, panned.
fn zoomed_rect(base: Rect, zoom: f32, pan: egui::Vec2) -> Rect {
    if zoom <= 1.0 {
        return base;
    }
    Rect::from_center_size(base.center() + pan, base.size() * zoom)
}

/// Pan kept so the zoomed picture still covers the unzoomed one.
fn clamp_pan(base: Rect, pan: egui::Vec2, zoom: f32) -> egui::Vec2 {
    let max = base.size() * (zoom - 1.0) / 2.0;
    egui::vec2(pan.x.clamp(-max.x, max.x), pan.y.clamp(-max.y, max.y))
}

// ---- Aa and the Mac's gestures (pure) ------------------------------------------------------

/// TextScale.selectable: only a window can be sized.
fn aa_selectable(active: Option<StreamSource>) -> bool {
    matches!(active, Some(StreamSource::Window(_)))
}

/// TextScale.offersOff: no Off while the running window streams on the Mac's virtual display (no
/// scale is 1× there); else not while the setting is on; offered before the Mac has said.
fn aa_offers_off(model: &AppModel) -> bool {
    let s = model.stream.settings.as_ref();
    if let (Some(StreamSource::Window(_)), Some(run)) =
        (model.stream.active, s.and_then(|s| s.stream.as_ref()))
    {
        return !run.on_virtual_display;
    }
    s.is_none_or(|s| !s.settings.virtual_display)
}

/// The ruler's detents left to right, as scales (None = Off).
fn aa_detents(offered: bool) -> Vec<Option<f64>> {
    let mut v: Vec<Option<f64>> = Vec::new();
    if offered {
        v.push(None);
    }
    v.extend(SCALES.iter().map(|s| Some(*s)));
    v
}

/// "Off", or the scale with trailing zeros dropped and "×": 0.5×, 1×, 1.25× (TextScale.title).
/// An untouched Aa without Off reads 1×.
fn aa_title(scale: Option<f64>, offered: bool) -> String {
    match scale {
        None if offered => "Off".into(),
        None => "1×".into(),
        Some(s) => {
            let mut t = format!("{s:.2}");
            while t.ends_with('0') {
                t.pop();
            }
            if t.ends_with('.') {
                t.pop();
            }
            format!("{t}×")
        }
    }
}

/// The Mac menu's actions, by the gesture name GestureChords.swift:133-138 maps to each:
/// swipeUp Mission Control, swipeDown App Exposé, swipeLeft next Space, swipeRight previous Space,
/// spread Show Desktop, pinch Apps (Launchpad).
const GESTURES: [(&str, &str); 6] = [
    ("Mission Control", "swipeUp"),
    ("App Exposé", "swipeDown"),
    ("Next Space", "swipeLeft"),
    ("Previous Space", "swipeRight"),
    ("Show Desktop", "spread"),
    ("Launchpad", "pinch"),
];

fn files_menu(ui: &mut egui::Ui, model: &AppModel, tx: &Sender<Command>) {
    ui.set_min_width(240.0);
    let mac = &model.stream.mac_name;
    ui.label(
        RichText::new(format!(
            "Drop files onto the picture to send them to {mac}."
        ))
        .size(theme::TEXT_SMALL)
        .color(theme::MUTED),
    );
    if model.stream.mac_files.unwrap_or(0) >= 2
        && ui.button(format!("Get Files from {mac}…")).clicked()
    {
        let _ = tx.send(Command::GetFiles);
        ui.close();
    }
    if model.stream.files_chip.as_ref().is_some_and(|c| c.active)
        && ui.button("Cancel Transfer").clicked()
    {
        let _ = tx.send(Command::CancelFiles);
        ui.close();
    }
}

/// The files chip (FileChip.swift): title, detail, progress, and its one or two
/// buttons, over the picture's lower left. Buttons are real egui buttons, so they
/// take keyboard focus and carry their names to UI Automation.
fn files_chip(ui: &mut egui::Ui, panel: Rect, chip: &crate::model::FileChip, tx: &Sender<Command>) {
    let width = 340.0_f32.min(panel.width() - 24.0).max(200.0);
    egui::Area::new(Id::unique("files-chip"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(panel.left() + 12.0, panel.bottom() - 136.0))
        .show(ui.ctx(), |ui| {
            widgets::panel_frame().show(ui, |ui| {
                ui.set_width(width - 28.0);
                ui.label(
                    RichText::new(&chip.title)
                        .size(theme::TEXT_ROW)
                        .color(theme::TEXT),
                );
                ui.label(
                    RichText::new(&chip.detail)
                        .size(theme::TEXT_SMALL)
                        .color(theme::MUTED),
                );
                if let Some(p) = chip.progress {
                    let bar = ui
                        .add(egui::ProgressBar::new(p.clamp(0.0, 1.0)).desired_width(width - 28.0));
                    let pct = format!("{} percent", (p.clamp(0.0, 1.0) * 100.0).round() as i32);
                    bar.widget_info(|| WidgetInfo::labeled(Role::ProgressIndicator, true, &pct));
                }
                ui.horizontal(|ui| {
                    if chip.asking {
                        if ui.button("Accept").clicked() {
                            let _ = tx.send(Command::AcceptIncomingFiles);
                        }
                        if ui.button("Decline").clicked() {
                            let _ = tx.send(Command::DeclineIncomingFiles);
                        }
                    } else if chip.active {
                        if ui.button("Cancel").clicked() {
                            let _ = tx.send(Command::CancelFiles);
                        }
                    } else if ui.button("Dismiss").clicked() {
                        let _ = tx.send(Command::DismissFiles);
                    }
                });
            });
        });
}

fn gesture_menu(ui: &mut egui::Ui, tx: &Sender<Command>) {
    ui.set_min_width(170.0);
    for (name, g) in GESTURES {
        if ui.button(name).clicked() {
            let _ = tx.send(Command::Gesture(g.to_string()));
            ui.close();
        }
    }
}

// ---- small drawing helpers ---------------------------------------------------------------

fn section(ui: &mut egui::Ui, title: &str) {
    ui.label(
        RichText::new(title)
            .size(theme::TEXT_GROUP)
            .color(theme::MUTED),
    );
}

fn app_row(
    ui: &mut egui::Ui,
    name: &str,
    sub: Option<&str>,
    icon: Option<&TextureHandle>,
    active: bool,
) -> egui::Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, ROW_H), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    if resp.has_focus() {
        widgets::focus_ring(ui.painter(), rect, 10);
    }
    let fill = if active {
        theme::CONTROL_OPEN
    } else if resp.hovered() {
        theme::CONTROL
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, CornerRadius::same(10), fill);
    let ir = Rect::from_center_size(pos2(rect.left() + 28.0, rect.center().y), vec2(32.0, 32.0));
    widgets::app_icon(ui, ir, name, icon, 9, 12.0);
    let x = rect.left() + 54.0;
    let (ny, color) = match sub {
        Some(sub) => {
            ui.painter().text(
                pos2(x, rect.center().y + 9.0),
                Align2::LEFT_CENTER,
                sub,
                FontId::proportional(11.0),
                theme::MUTED,
            );
            (rect.center().y - 7.0, theme::TEXT)
        }
        None => (rect.center().y, theme::TEXT),
    };
    ui.painter().text(
        pos2(x, ny),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(15.0),
        color,
    );
    resp
}

fn capsule(p: &egui::Painter, anchor: Align2, at: Pos2, text: &str, color: Color32) {
    let g = p.layout_no_wrap(text.to_string(), FontId::proportional(13.0), color);
    let size = g.size() + vec2(24.0, 14.0);
    let rect = anchor.anchor_size(at, size);
    p.rect_filled(rect, CornerRadius::same(255), theme::BAR);
    p.rect_stroke(
        rect,
        CornerRadius::same(255),
        Stroke::new(1.0, theme::CONTROL_OPEN),
        StrokeKind::Inside,
    );
    p.galley(rect.min + vec2(12.0, 7.0), g, color);
}

/// Fallback pointer when the Mac has sent no shape.
fn draw_arrow(p: &egui::Painter, at: Pos2) {
    let pts = vec![
        at,
        at + vec2(0.0, 17.0),
        at + vec2(4.0, 13.0),
        at + vec2(7.0, 20.0),
        at + vec2(10.0, 19.0),
        at + vec2(7.0, 12.0),
        at + vec2(13.0, 12.0),
    ];
    p.add(egui::Shape::convex_polygon(
        pts,
        Color32::WHITE,
        Stroke::new(1.0, Color32::BLACK),
    ));
}

// ---- TEST ONLY mock cases ----------------------------------------------------------------

/// A labelled sample picture: a gradient with a grid and some blocks (no real Mac).
fn sample_picture(w: u32, h: u32, hue: f32) -> Vec<u8> {
    let mut v = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let fx = x as f32 / w as f32;
            let fy = y as f32 / h as f32;
            let mut rgb = [
                (40.0 + 150.0 * fx * (1.0 - hue)) as u8,
                (60.0 + 120.0 * fy) as u8,
                (110.0 + 120.0 * (1.0 - fx) * hue + 60.0 * fy) as u8,
            ];
            let step = (w / 16).max(8);
            if x % step == 0 || y % step == 0 {
                rgb = [
                    rgb[0].saturating_add(60),
                    rgb[1].saturating_add(60),
                    rgb[2].saturating_add(60),
                ];
            }
            let i = ((y * w + x) * 4) as usize;
            v[i] = rgb[2];
            v[i + 1] = rgb[1];
            v[i + 2] = rgb[0];
            v[i + 3] = 255;
        }
    }
    v
}

fn rgba_of_bgra(bgra: &[u8]) -> Vec<u8> {
    bgra.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[2], p[1], p[0], 255])
        .collect()
}

/// TEST ONLY: fill `model` (and `video` with a sample frame) for a stream-screen SILL_TEST_MOCK case.
pub fn mock_case(case: &str, model: &mut AppModel, video: &VideoSlot) {
    use sill_proto::switcher::AppInfo;
    if !matches!(
        case,
        "stream-desktop"
            | "stream-drawer"
            | "stream-locked"
            | "stream-reconnecting"
            | "stream-other-user"
            | "stream-menu"
            | "stream-files"
            | "stream-pairing"
            | "stream-tour"
    ) {
        return;
    }
    model.screen = Screen::Stream;
    model.prefs.tour_version = tour::VERSION; // mocks are not a first run, bar stream-tour
    let s = &mut model.stream;
    s.mac_name = "Sample Mac mini".into();
    s.mac_key_repeat = true;
    s.mac_gestures = true;
    if case == "stream-desktop" {
        s.desktop_displays = Some(3);
        s.desktop_display = Some(2);
        s.desktop_display_names = vec!["Main".into(), "DELL U2723QE".into(), "Sidecar".into()];
    }
    s.menus = Some(sample_menus(&mut s.menu_items));
    let win = |id, title: &str, app: &str, bundle: &str| WindowInfo {
        id,
        title: title.into(),
        app_name: app.into(),
        bundle_id: bundle.into(),
        width: 1200,
        height: 800,
    };
    s.windows = vec![
        win(1, "Sample notes", "Sample Notes", "sample.notes"),
        win(2, "Sample browser", "Sample Browser", "sample.browser"),
        win(3, "Sample editor", "Sample Editor", "sample.editor"),
    ];
    s.apps = [
        "Sample Browser",
        "Sample Calendar",
        "Sample Editor",
        "Sample Notes",
        "Sample Terminal",
    ]
    .iter()
    .map(|n| AppInfo {
        name: n.to_string(),
        bundle_id: format!("sample.{}", n.to_lowercase().replace("sample ", "")),
    })
    .collect();
    s.active = Some(if case == "stream-desktop" {
        StreamSource::Desktop
    } else {
        StreamSource::Window(2)
    });
    for (i, id) in [1u32, 2].iter().enumerate() {
        let bgra = sample_picture(160, 100, i as f32 * 0.6);
        s.thumbnails.insert(
            *id,
            Picture {
                width: 160,
                height: 100,
                rgba: std::sync::Arc::new(rgba_of_bgra(&bgra)),
                generation: 1,
            },
        );
    }
    for (i, b) in ["sample.notes", "sample.browser"].iter().enumerate() {
        let bgra = sample_picture(32, 32, 0.3 + i as f32 * 0.4);
        s.icons.insert(
            b.to_string(),
            Picture {
                width: 32,
                height: 32,
                rgba: std::sync::Arc::new(rgba_of_bgra(&bgra)),
                generation: 1,
            },
        );
    }
    match case {
        // The Mac's own screen locked: its lock screen streams under no cover.
        "stream-locked" => {
            s.locked = Some("Sample Mac mini is locked. Unlock it to keep using it.".into())
        }
        "stream-other-user" => {
            s.locked = Some("Another user started controlling Sample Mac mini.".into());
            s.cover = Some(Cover {
                title: "Another user started controlling this Mac.".into(),
                detail: Some("Sill shows it again when they sign out.".into()),
            });
        }
        "stream-reconnecting" => s.reconnecting = Some("Reconnecting to Sample Mac mini…".into()),
        _ => {}
    }
    if case == "stream-files" {
        s.mac_files = Some(2);
        s.session_paired = Some(true);
        s.mac_clipboard = true;
        s.mac_clipboard_images = true;
        s.files_chip = Some(crate::model::FileChip {
            title: "Receiving 3 files".into(),
            detail: "From Sample Mac mini · 12.6 MB of 30.0 MB".into(),
            progress: Some(0.42),
            asking: false,
            active: true,
        });
    }
    if case == "stream-pairing" {
        s.pairing = PairingState::CodeShown {
            mac: "Sample Mac mini".into(),
            address: None,
        };
    }
    if case == "stream-tour" {
        s.mac_files = Some(2);
        model.prefs.tour_version = 0;
    }
    s.link_line = (case == "stream-desktop")
        .then(|| "The link can’t keep up with Pro. Lower it in Settings.".into());
    s.cursor.mac_position = Some((0.62, 0.4));
    let (w, h) = (1280u32, 800u32);
    if let Ok(mut slot) = video.lock() {
        *slot = Some(VideoFrame {
            width: w,
            height: h,
            stride: w * 4,
            bgra: sample_picture(w, h, 0.5),
            serial: 1,
        });
    }
}

/// TEST ONLY: sample menus (and the fetched items of two of them).
fn sample_menus(
    items: &mut HashMap<String, sill_proto::menu::MacMenu>,
) -> sill_proto::menu::MacMenu {
    use sill_proto::menu::{MacMenu, MacMenuItem};
    let top = |id: &str, t: &str| MacMenuItem {
        id: Some(id.into()),
        title: Some(t.into()),
        submenu: Some(true),
        ..Default::default()
    };
    let leaf =
        |id: &str, t: &str, key: Option<&str>, enabled: bool, mark: Option<&str>| MacMenuItem {
            id: Some(id.into()),
            title: Some(t.into()),
            key: key.map(Into::into),
            enabled: Some(enabled),
            mark: mark.map(Into::into),
            ..Default::default()
        };
    let sep = MacMenuItem {
        separator: Some(true),
        ..Default::default()
    };
    let file = vec![
        leaf("1.0", "New Window", Some("⌘N"), true, None),
        leaf("1.1", "Open…", Some("⌘O"), true, None),
        MacMenuItem {
            submenu: Some(true),
            ..top("1.2", "Open Recent")
        },
        sep.clone(),
        leaf("1.4", "Save", Some("⌘S"), false, None),
        leaf("1.5", "Save As…", Some("⇧⌘S"), true, None),
        sep,
        leaf("1.7", "Word Wrap", None, true, Some("✓")),
    ];
    items.insert(
        "1".into(),
        MacMenu {
            version: Some(1),
            menu: Some("File".into()),
            items: Some(file),
            ..Default::default()
        },
    );
    items.insert(
        "2".into(),
        MacMenu {
            version: Some(1),
            menu: Some("Edit".into()),
            items: Some(vec![
                leaf("2.0", "Undo", Some("⌘Z"), true, None),
                leaf("2.1", "Redo", Some("⇧⌘Z"), false, None),
            ]),
            stale: Some(true),
            ..Default::default()
        },
    );
    MacMenu {
        version: Some(1),
        app: Some("Sample Editor".into()),
        menus: Some(vec![
            top("1", "File"),
            top("2", "Edit"),
            top("3", "View"),
            top("4", "Window"),
        ]),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aa_detents_and_titles_follow_textscale() {
        assert_eq!(aa_detents(true).len(), 6);
        assert_eq!(
            aa_detents(false),
            vec![Some(0.5), Some(0.75), Some(1.0), Some(1.25), Some(1.5)]
        );
        assert_eq!(aa_title(None, true), "Off");
        assert_eq!(aa_title(None, false), "1×");
        assert_eq!(aa_title(Some(1.0), true), "1×");
        assert_eq!(aa_title(Some(0.5), true), "0.5×");
        assert_eq!(aa_title(Some(1.25), true), "1.25×");
    }

    #[test]
    fn aa_is_usable_only_over_a_window() {
        assert!(aa_selectable(Some(StreamSource::Window(3))));
        assert!(!aa_selectable(Some(StreamSource::Desktop)));
        assert!(!aa_selectable(Some(StreamSource::None)));
        assert!(!aa_selectable(None));
    }

    #[test]
    fn zoom_scales_about_the_centre_and_pan_is_clamped() {
        let base = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        assert_eq!(zoomed_rect(base, 1.0, vec2(50.0, 50.0)), base);
        let z = zoomed_rect(base, 2.0, egui::Vec2::ZERO);
        assert_eq!(z.size(), vec2(1600.0, 1200.0));
        assert_eq!(z.center(), base.center());
        assert_eq!(
            clamp_pan(base, vec2(9999.0, -9999.0), 2.0),
            vec2(400.0, -300.0)
        );
    }

    #[test]
    fn gestures_use_the_hosts_names() {
        let names: Vec<_> = GESTURES.iter().map(|(_, g)| *g).collect();
        assert_eq!(
            names,
            [
                "swipeUp",
                "swipeDown",
                "swipeLeft",
                "swipeRight",
                "spread",
                "pinch"
            ]
        );
    }
}
