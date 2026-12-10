#![windows_subsystem = "windows"]
mod backend;
mod store;

use backend::{Ev, Job, Req};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Id, Key, Layout, Margin, Modifiers, RichText,
    Sense, Stroke, TextStyle, Vec2,
};
use std::sync::{Arc, Mutex};
use store::*;

const LEAF: Color32 = Color32::from_rgb(63, 166, 107);
const WIDTH: f32 = 760.0;
const CLAUDE_MODELS: [(&str, &str); 4] = [("", "Standard"), ("opus", "Opus"), ("sonnet", "Sonnet"), ("haiku", "Haiku")];

#[derive(Clone, Copy)]
struct Pal {
    bg: Color32,
    side: Color32,
    text: Color32,
    weak: Color32,
    bubble: Color32,
    border: Color32,
    code: Color32,
    input: Color32,
    err: Color32,
}

fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

fn pal(dark: bool) -> Pal {
    if dark {
        Pal {
            bg: hex(0x171717),
            side: hex(0x111111),
            text: hex(0xececec),
            weak: hex(0x8e8e8e),
            bubble: hex(0x2a2a2a),
            border: hex(0x333333),
            code: hex(0x212121),
            input: hex(0x212121),
            err: hex(0xf87171),
        }
    } else {
        Pal {
            bg: hex(0xffffff),
            side: hex(0xf9f9f9),
            text: hex(0x0d0d0d),
            weak: hex(0x8a8a8a),
            bubble: hex(0xf1f1f1),
            border: hex(0xe3e3e3),
            code: hex(0xf6f6f6),
            input: hex(0xffffff),
            err: hex(0xdc2626),
        }
    }
}

fn apply_theme(ctx: &egui::Context, dark: bool) {
    let p = pal(dark);
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = p.bg;
    v.window_fill = p.bg;
    v.extreme_bg_color = p.input;
    v.faint_bg_color = p.bubble;
    v.code_bg_color = p.code;
    v.override_text_color = Some(p.text);
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.window_corner_radius = CornerRadius::same(14);
    v.menu_corner_radius = CornerRadius::same(12);
    v.selection.bg_fill = if dark { hex(0x3d4a5c) } else { hex(0xcfe0ff) };
    v.selection.stroke = Stroke::new(1.0_f32, p.text);
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(8);
        w.bg_stroke = Stroke::NONE;
        w.expansion = 0.0;
        w.fg_stroke.color = p.text;
    }
    v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.inactive.bg_fill = p.bubble;
    v.widgets.hovered.weak_bg_fill = p.bubble;
    v.widgets.hovered.bg_fill = p.border;
    v.widgets.active.weak_bg_fill = p.border;
    v.widgets.open.weak_bg_fill = p.bubble;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 6.0);
        s.spacing.button_padding = Vec2::new(10.0, 5.0);
        s.text_styles.insert(TextStyle::Body, FontId::proportional(15.0));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(14.0));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(12.0));
        s.text_styles.insert(TextStyle::Monospace, FontId::monospace(13.0));
    });
}

struct App {
    d: Data,
    cur: u64, // selected chat id, 0 = new chat
    input: String,
    job: Option<(u64, Job)>,
    models: Arc<Mutex<Option<Vec<String>>>>,
    settings_open: bool,
    tab: usize,
    confirm_clear: bool,
    dark: bool, // effective theme (may follow Windows)
    themed: Option<bool>,
    focused: bool,
    setup: Arc<Mutex<backend::Setup>>,
    was_busy: bool,
}

impl App {
    fn new(cc: &eframe::CreationContext) -> Self {
        let mut f = egui::FontDefinitions::default();
        for (name, file, fam) in [("ui", "segoeui.ttf", FontFamily::Proportional), ("mono", "consola.ttf", FontFamily::Monospace)] {
            if let Ok(b) = std::fs::read(format!("C:\\Windows\\Fonts\\{file}")) {
                f.font_data.insert(name.into(), Arc::new(egui::FontData::from_owned(b)));
                f.families.get_mut(&fam).unwrap().insert(0, name.into());
            }
        }
        // Segoe UI Symbol as fallback for icons like ✕ ↻ ☀ (otherwise they render as boxes)
        if let Ok(b) = std::fs::read("C:\\Windows\\Fonts\\seguisym.ttf") {
            f.font_data.insert("sym".into(), Arc::new(egui::FontData::from_owned(b)));
            let fam = f.families.get_mut(&FontFamily::Proportional).unwrap();
            let at = fam.iter().position(|n| n == "ui").map_or(0, |i| i + 1);
            fam.insert(at, "sym".into());
        }
        cc.egui_ctx.set_fonts(f);
        let d = Data::load();
        let cur = d.chats.first().map_or(0, |c| c.id);
        let app = App { d, cur, input: String::new(), job: None, models: Default::default(), settings_open: false, tab: 0, confirm_clear: false, dark: false, themed: None, focused: false, setup: Default::default(), was_busy: false };
        app.refresh_models(&cc.egui_ctx);
        backend::check(app.setup.clone(), cc.egui_ctx.clone());
        app
    }

    fn refresh_models(&self, ctx: &egui::Context) {
        let m = self.models.clone();
        let url = self.d.ollama_url.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            *m.lock().unwrap() = backend::ollama_models(&url);
            ctx.request_repaint();
        });
    }

    fn idx(&self) -> Option<usize> {
        self.d.chats.iter().position(|c| c.id == self.cur)
    }

    fn model(&self) -> ModelSel {
        self.idx().map_or(self.d.last.clone(), |i| self.d.chats[i].model.clone())
    }

    fn dir(&self) -> String {
        self.idx().map_or(self.d.dir.clone(), |i| self.d.chats[i].dir.clone())
    }

    fn set_model(&mut self, m: ModelSel) {
        if let Some(i) = self.idx() {
            let c = &mut self.d.chats[i];
            if c.model.p != m.p {
                c.session = None;
            }
            c.model = m.clone();
        }
        self.d.last = m;
        self.d.save();
    }

    fn set_dir(&mut self, dir: String) {
        if let Some(i) = self.idx() {
            self.d.chats[i].dir = dir.clone();
            self.d.chats[i].session = None; // CLI sessions are tied to the folder
        }
        self.d.dir = dir;
        self.d.save();
    }

    fn send(&mut self, ctx: &egui::Context) {
        let text = self.input.trim().to_string();
        if text.is_empty() || self.job.is_some() {
            return;
        }
        if self.idx().is_none() {
            let id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
            self.d.chats.insert(0, Chat { id, model: self.d.last.clone(), dir: self.d.dir.clone(), ..Default::default() });
            self.cur = id;
        }
        let i = self.idx().unwrap();
        let c = &mut self.d.chats[i];
        let history = c
            .msgs
            .iter()
            .filter_map(|m| match m.role {
                Role::User => Some((true, m.text.clone())),
                Role::Assistant => Some((false, m.text.clone())),
                _ => None,
            })
            .collect();
        if c.title.is_empty() {
            c.title = backend::trunc(text.lines().next().unwrap_or(""), 40);
        }
        c.msgs.push(Msg { role: Role::User, text: text.clone() });
        let req = Req {
            provider: c.model.p,
            model: c.model.m.clone(),
            prompt: text,
            dir: c.dir.clone(),
            session: c.session.clone(),
            auto: self.d.auto,
            history,
            ollama: self.d.ollama_url.clone(),
        };
        self.job = Some((c.id, backend::start(req, ctx.clone())));
        self.input.clear();
        self.d.save();
    }

    fn poll(&mut self) {
        let Some((cid, job)) = &self.job else { return };
        let cid = *cid;
        let evs: Vec<Ev> = job.rx.try_iter().collect();
        let Data { chats, usage, .. } = &mut self.d;
        let mut chat = chats.iter_mut().find(|c| c.id == cid);
        let prov = chat.as_ref().map_or(Provider::Claude, |c| c.model.p) as usize;
        let mut done = false;
        for ev in evs {
            match ev {
                Ev::Usage(u) => usage[prov].add(&u),
                Ev::Limits(l) => usage[prov].set_limits(l),
                Ev::Done => done = true,
                ev => {
                    let Some(c) = chat.as_deref_mut() else { continue };
                    match ev {
                        Ev::Text(t, block) => match c.msgs.last_mut() {
                            Some(m) if m.role == Role::Assistant => {
                                if block && !m.text.is_empty() {
                                    m.text.push_str("\n\n");
                                }
                                m.text.push_str(&t);
                            }
                            _ => c.msgs.push(Msg { role: Role::Assistant, text: t }),
                        },
                        Ev::Tool(t) => c.msgs.push(Msg { role: Role::Tool, text: t }),
                        Ev::Error(e) => c.msgs.push(Msg { role: Role::Error, text: e }),
                        Ev::Session(s) => c.session = Some(s),
                        _ => {}
                    }
                }
            }
        }
        if done {
            self.job = None;
            self.d.save();
        }
    }

    // ---------- UI ----------

    fn sidebar(&mut self, ctx: &egui::Context, p: Pal) {
        let frame = Frame::new().fill(p.side).inner_margin(Margin::same(12));
        egui::SidePanel::left("side").exact_width(240.0).resizable(false).frame(frame).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("🍃").size(20.0).color(LEAF));
                ui.label(RichText::new("Leaf").size(18.0).strong());
            });
            ui.add_space(14.0);
            if row(ui, p, "+   Neuer Chat", false).clicked() {
                self.cur = 0;
                self.input.clear();
            }
            ui.add_space(10.0);
            ui.label(RichText::new("Chats").small().color(p.weak));
            let (mut pick, mut del) = (None, None);
            egui::ScrollArea::vertical().max_height((ui.available_height() - 80.0).max(50.0)).show(ui, |ui| {
                for c in &self.d.chats {
                    let r = row(ui, p, &backend::trunc(&c.title, 24), c.id == self.cur);
                    // hover shows a delete "x" on the right
                    let x = egui::Rect::from_center_size(r.rect.right_center() - Vec2::new(16.0, 0.0), Vec2::splat(22.0));
                    let over_x = r.hover_pos().is_some_and(|pos| x.contains(pos));
                    if r.hovered() {
                        if over_x {
                            ui.painter().rect_filled(x, 6.0, p.border);
                        }
                        let (c0, s) = (x.center(), 4.0);
                        let st = Stroke::new(1.5_f32, if over_x { p.text } else { p.weak });
                        ui.painter().line_segment([c0 + Vec2::new(-s, -s), c0 + Vec2::new(s, s)], st);
                        ui.painter().line_segment([c0 + Vec2::new(-s, s), c0 + Vec2::new(s, -s)], st);
                    }
                    if r.clicked() {
                        if over_x { del = Some(c.id) } else { pick = Some(c.id) }
                    }
                    r.context_menu(|ui| {
                        if ui.button("Löschen").clicked() {
                            del = Some(c.id);
                            ui.close();
                        }
                    });
                }
            });
            if let Some(id) = pick {
                self.cur = id;
            }
            if let Some(id) = del {
                if self.job.as_ref().is_some_and(|j| j.0 == id) {
                    self.job.take().unwrap().1.stop();
                }
                self.d.chats.retain(|c| c.id != id);
                if self.cur == id {
                    self.cur = 0;
                }
                self.d.save();
            }
            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                if row(ui, p, "⚙   Einstellungen", false).clicked() {
                    self.settings_open = true;
                }
            });
        });
    }

    fn composer(&mut self, ctx: &egui::Context, p: Pal) {
        let frame = Frame::new().fill(p.bg).inner_margin(Margin { left: 0, right: 0, top: 6, bottom: 18 });
        egui::TopBottomPanel::bottom("composer").frame(frame).show_separator_line(false).show(ctx, |ui| {
            let (mut do_send, mut do_stop) = (false, false);
            column(ui, WIDTH, |ui| {
                Frame::new()
                    .fill(p.input)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .corner_radius(22)
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        let id = Id::new("input");
                        if !self.focused {
                            ui.memory_mut(|m| m.request_focus(id));
                            self.focused = true;
                        }
                        if ui.memory(|m| m.has_focus(id)) && ui.input_mut(|i| i.consume_key(if self.d.enter_send { Modifiers::NONE } else { Modifiers::COMMAND }, Key::Enter)) {
                            do_send = true;
                        }
                        let hint = format!("Nachricht an {}", self.model().label());
                        egui::ScrollArea::vertical().max_height(200.0).show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut self.input)
                                    .id(id)
                                    .frame(false)
                                    .hint_text(RichText::new(hint).color(p.weak))
                                    .desired_rows(1)
                                    .desired_width(f32::INFINITY)
                                    .margin(Margin::ZERO),
                            );
                        });
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            self.model_picker(ui, p);
                            self.auto_pill(ui, p);
                            let dir = self.dir();
                            let name = std::path::Path::new(&dir).file_name().map_or(dir.clone(), |n| n.to_string_lossy().into());
                            let b = egui::Button::new(RichText::new(format!("▱ {}", backend::trunc(&name, 18))).size(13.0).color(p.weak));
                            if ui.add(b).on_hover_text(format!("Arbeitsordner: {dir}")).clicked() {
                                if let Some(f) = rfd::FileDialog::new().set_directory(&dir).pick_folder() {
                                    self.set_dir(f.to_string_lossy().into());
                                }
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let running = self.job.is_some();
                                let (rect, r) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
                                let active = running || !self.input.trim().is_empty();
                                ui.painter().circle_filled(rect.center(), 16.0, if active { p.text } else { p.border });
                                let icon = if running { "■" } else { "↑" };
                                ui.painter().text(rect.center(), Align2::CENTER_CENTER, icon, FontId::proportional(16.0), p.bg);
                                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    if running { do_stop = true } else { do_send = true }
                                }
                            });
                        });
                    });
            });
            if do_stop {
                if let Some((_, j)) = &self.job {
                    j.stop();
                }
            }
            if do_send {
                self.send(ui.ctx());
            }
        });
    }

    fn model_picker(&mut self, ui: &mut egui::Ui, p: Pal) {
        let cur = self.model();
        let mut pick = None;
        let opt = |ui: &mut egui::Ui, pick: &mut Option<ModelSel>, m: ModelSel, label: &str| {
            if ui.selectable_label(cur == m, label).clicked() {
                *pick = Some(m);
            }
        };
        egui::ComboBox::from_id_salt("model")
            .selected_text(RichText::new(cur.label()).size(13.0).color(p.text))
            .height(420.0)
            .show_ui(ui, |ui| {
                ui.set_min_width(200.0);
                ui.label(RichText::new("Claude Code").small().color(p.weak));
                for (m, l) in CLAUDE_MODELS {
                    opt(ui, &mut pick, ModelSel { p: Provider::Claude, m: m.into() }, l);
                }
                ui.separator();
                ui.label(RichText::new("Codex").small().color(p.weak));
                opt(ui, &mut pick, ModelSel { p: Provider::Codex, m: String::new() }, "Standard");
                ui.separator();
                ui.label(RichText::new("Ollama (lokal)").small().color(p.weak));
                match self.models.lock().unwrap().clone() {
                    Some(v) if !v.is_empty() => {
                        for m in v {
                            opt(ui, &mut pick, ModelSel { p: Provider::Ollama, m: m.clone() }, &m);
                        }
                    }
                    Some(_) => {
                        ui.label(RichText::new("Keine Modelle – ollama pull <name>").small().color(p.weak));
                    }
                    None => {
                        ui.label(RichText::new("Ollama nicht erreichbar").small().color(p.weak));
                    }
                }
                if ui.small_button("↻ Aktualisieren").clicked() {
                    self.refresh_models(ui.ctx());
                }
            });
        if let Some(m) = pick {
            self.set_model(m);
        }
    }

    fn auto_pill(&mut self, ui: &mut egui::Ui, p: Pal) {
        let on = self.d.auto;
        let (fg, bg, st) = if on { (p.bg, p.text, p.text) } else { (p.weak, Color32::TRANSPARENT, p.border) };
        let b = egui::Button::new(RichText::new("Auto").size(13.0).color(fg)).fill(bg).stroke(Stroke::new(1.0_f32, st)).corner_radius(12);
        let tip = match (self.model().p, on) {
            (Provider::Claude, true) => "Auto an: Claude bearbeitet Dateien und führt Befehle ohne Rückfrage aus.",
            (Provider::Claude, false) => "Auto aus: Aktionen, die eine Freigabe brauchen, werden abgelehnt.",
            (Provider::Codex, true) => "Auto an: --full-auto (Sandbox, Arbeitsordner beschreibbar).",
            (Provider::Codex, false) => "Auto aus: nur lesen (read-only Sandbox).",
            (Provider::Ollama, true) => "Auto an: das lokale Modell darf PowerShell-Befehle im Arbeitsordner ausführen.",
            (Provider::Ollama, false) => "Auto aus: reiner Chat.",
        };
        if ui.add(b).on_hover_text(tip).clicked() {
            self.d.auto = !on;
            self.d.save();
        }
    }

    fn messages(&mut self, ctx: &egui::Context, p: Pal) {
        egui::CentralPanel::default().frame(Frame::new().fill(p.bg)).show(ctx, |ui| {
            let running = self.job.as_ref().is_some_and(|j| j.0 == self.cur);
            let chat = self.d.chats.iter().find(|c| c.id == self.cur).filter(|c| !c.msgs.is_empty());
            let Some(c) = chat else {
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() * 0.36);
                    ui.label(RichText::new("🍃").size(44.0).color(LEAF));
                    ui.add_space(6.0);
                    ui.label(RichText::new("Womit kann ich helfen?").size(24.0));
                    if self.setup.lock().unwrap().have.contains(&Some(false)) {
                        ui.add_space(14.0);
                        let b = egui::Button::new(RichText::new("Leaf einrichten").color(p.bg)).fill(p.text).corner_radius(12);
                        if ui.add(b).on_hover_text("Claude Code, Codex und Ollama automatisch installieren").clicked() {
                            self.settings_open = true;
                            self.tab = 2;
                        }
                    }
                });
                return;
            };
            egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink(false).show(ui, |ui| {
                ui.add_space(28.0);
                column(ui, WIDTH, |ui| {
                    for m in c.msgs.iter().filter(|m| self.d.show_tools || m.role != Role::Tool) {
                        msg(ui, p, m);
                        ui.add_space(14.0);
                    }
                    if running {
                        ui.add(egui::Spinner::new().size(16.0).color(p.weak));
                    }
                });
                ui.add_space(20.0);
            });
        });
    }

    fn settings(&mut self, ctx: &egui::Context, p: Pal) {
        let mut close = false;
        let frame = Frame::new().fill(p.bg).corner_radius(16).inner_margin(Margin::same(22)).stroke(Stroke::new(1.0_f32, p.border));
        let r = egui::Modal::new(Id::new("settings")).frame(frame).show(ctx, |ui| {
            ui.set_width(660.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Einstellungen").size(19.0).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("✕").clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(14.0);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(150.0);
                    for (i, t) in ["Allgemein", "Darstellung", "Konten", "Usage"].into_iter().enumerate() {
                        if row(ui, p, t, self.tab == i).clicked() {
                            self.tab = i;
                            self.confirm_clear = false;
                        }
                    }
                });
                ui.add_space(18.0);
                ui.vertical(|ui| {
                    ui.set_min_height(400.0);
                    egui::ScrollArea::vertical().max_height(440.0).auto_shrink([false, true]).show(ui, |ui| match self.tab {
                        0 => self.tab_general(ui, p),
                        1 => self.tab_look(ui, p),
                        2 => self.tab_accounts(ui, p),
                        _ => self.tab_usage(ui, p),
                    });
                });
            });
        });
        if close || r.should_close() {
            self.settings_open = false;
            self.confirm_clear = false;
            self.d.save();
        }
    }

    fn tab_general(&mut self, ui: &mut egui::Ui, p: Pal) {
        head(ui, "Allgemein");
        item(ui, p, "Auto-Mode", "Modelle arbeiten selbstständig ohne Rückfragen. Auch im Eingabefeld umschaltbar.", |ui| {
            switch(ui, p, &mut self.d.auto);
        });
        let desc = if self.d.enter_send { "Umschalt+Enter macht eine neue Zeile." } else { "Strg+Enter sendet, Enter macht eine neue Zeile." };
        item(ui, p, "Mit Enter senden", desc, |ui| {
            switch(ui, p, &mut self.d.enter_send);
        });
        let dir = self.d.dir.clone();
        let mut pick = false;
        item(ui, p, "Standard-Arbeitsordner", &dir, |ui| pick = ui.button("Ändern").clicked());
        if pick {
            if let Some(f) = rfd::FileDialog::new().set_directory(&dir).pick_folder() {
                self.d.dir = f.to_string_lossy().into();
            }
        }
        let mut refresh = false;
        item(ui, p, "Ollama-Adresse", "Für Ollama auf einem anderen Rechner im Netzwerk.", |ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut self.d.ollama_url).desired_width(190.0));
            refresh = r.lost_focus();
        });
        if refresh {
            self.refresh_models(ui.ctx());
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);
        let n = self.d.chats.len();
        let mut clear = false;
        item(ui, p, "Alle Chats löschen", &format!("{n} Chats. Kann nicht rückgängig gemacht werden."), |ui| {
            if self.confirm_clear {
                let b = egui::Button::new(RichText::new("Wirklich löschen").color(Color32::WHITE)).fill(p.err).corner_radius(8);
                clear = ui.add(b).clicked();
            } else if ui.add_enabled(n > 0, egui::Button::new("Löschen")).clicked() {
                self.confirm_clear = true;
            }
        });
        if clear {
            if let Some((_, j)) = self.job.take() {
                j.stop();
            }
            self.d.chats.clear();
            self.cur = 0;
            self.confirm_clear = false;
            self.d.save();
        }
    }

    fn tab_look(&mut self, ui: &mut egui::Ui, p: Pal) {
        head(ui, "Darstellung");
        let sel = if self.d.follow_system { 2 } else { self.d.dark as usize };
        item(ui, p, "Design", "Hell, dunkel oder wie Windows.", |ui| {
            if let Some(i) = seg(ui, p, &["Hell", "Dunkel", "System"], sel) {
                self.d.follow_system = i == 2;
                if i < 2 {
                    self.d.dark = i == 1;
                }
            }
        });
        const SIZES: [f32; 4] = [0.9, 1.0, 1.15, 1.3];
        let cur = SIZES.iter().position(|z| (z - self.d.zoom).abs() < 0.01).unwrap_or(1);
        item(ui, p, "Textgröße", "Skaliert die ganze Oberfläche.", |ui| {
            if let Some(i) = seg(ui, p, &["Klein", "Normal", "Groß", "Sehr groß"], cur) {
                self.d.zoom = SIZES[i];
            }
        });
        item(ui, p, "Arbeitsschritte anzeigen", "Zeigt Befehle und Dateiänderungen der Modelle im Chat.", |ui| {
            switch(ui, p, &mut self.d.show_tools);
        });
    }

    fn tab_accounts(&mut self, ui: &mut egui::Ui, p: Pal) {
        head(ui, "Konten");
        let (have, busy, msg) = {
            let s = self.setup.lock().unwrap();
            (s.have, s.busy, s.msg.clone())
        };
        let mut install: Vec<Provider> = vec![];
        for prov in Provider::ALL {
            let desc = match (prov, have[prov as usize]) {
                (_, None) => "Wird geprüft …",
                (_, Some(false)) => "Nicht installiert.",
                (Provider::Ollama, _) => "Installiert. Modelle: ollama pull <name>",
                (Provider::Claude, _) => "Installiert. Anmeldung mit Pro/Max, im Terminal /login eingeben.",
                (Provider::Codex, _) => "Installiert. Anmeldung mit ChatGPT Plus/Pro.",
            };
            item(ui, p, prov.name(), desc, |ui| {
                if busy == Some(prov) {
                    ui.add(egui::Spinner::new().size(14.0).color(p.weak));
                } else if have[prov as usize] == Some(false) {
                    if ui.add_enabled(busy.is_none(), egui::Button::new("Installieren")).clicked() {
                        install = vec![prov];
                    }
                } else if prov != Provider::Ollama && ui.button("Anmelden").clicked() {
                    backend::login(prov);
                }
            });
        }
        let missing: Vec<Provider> = Provider::ALL.into_iter().filter(|p| have[*p as usize] == Some(false)).collect();
        if missing.len() > 1 && busy.is_none() {
            let b = egui::Button::new(RichText::new("Alles Fehlende installieren").color(p.bg)).fill(p.text).corner_radius(10);
            if ui.add(b).clicked() {
                install = missing;
            }
        }
        if !msg.is_empty() {
            ui.label(RichText::new(&msg).small().color(p.weak));
        }
        if !install.is_empty() {
            backend::install(install, self.setup.clone(), ui.ctx().clone());
        }
    }

    fn tab_usage(&mut self, ui: &mut egui::Ui, p: Pal) {
        head(ui, "Usage");
        for prov in Provider::ALL {
            let b = &self.d.usage[prov as usize];
            ui.label(RichText::new(prov.name()).size(14.0).strong());
            let (t, all) = (b.today(), &b.total);
            let cache = if t.cached > 0 { format!(" · {} Cache", tok(t.cached)) } else { String::new() };
            let line = format!("Heute: {} Anfragen · {} ein · {} aus{cache}", t.requests, tok(t.input), tok(t.output));
            ui.label(RichText::new(line).small().color(p.weak));
            ui.label(RichText::new(format!("Gesamt: {} Anfragen · {} Tokens", all.requests, tok(all.input + all.output))).small().color(p.weak));
            if all.cost > 0.0 {
                ui.label(RichText::new(format!("≈ {:.2} $ API-Gegenwert (über dein Abo abgedeckt)", all.cost)).small().color(p.weak));
            }
            if prov == Provider::Ollama {
                ui.label(RichText::new("Läuft lokal – keine Limits.").small().color(p.weak));
            } else {
                for name in [backend::LIMIT_5H, backend::LIMIT_WEEK] {
                    let empty = Limit { label: name.into(), ..Default::default() };
                    bar(ui, p, b.limits.iter().find(|l| l.label == name).unwrap_or(&empty));
                }
            }
            ui.add_space(14.0);
        }
        if ui.button("Statistik zurücksetzen").clicked() {
            self.d.usage = Default::default();
            self.d.save();
        }
    }
}

fn head(ui: &mut egui::Ui, t: &str) {
    ui.label(RichText::new(t).size(16.0).strong());
    ui.add_space(12.0);
}

/// One settings row: title + description on the left, control on the right.
fn item(ui: &mut egui::Ui, p: Pal, title: &str, desc: &str, ctrl: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        let w = (ui.available_width() - 220.0).max(120.0);
        ui.vertical(|ui| {
            ui.set_width(w);
            ui.label(RichText::new(title).size(14.0));
            if !desc.is_empty() {
                ui.add(egui::Label::new(RichText::new(desc).small().color(p.weak)).wrap());
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), ctrl);
    });
    ui.add_space(12.0);
}

fn switch(ui: &mut egui::Ui, p: Pal, on: &mut bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(Vec2::new(38.0, 22.0), Sense::click());
    if r.clicked() {
        *on = !*on;
    }
    let t = ui.ctx().animate_bool(r.id, *on);
    ui.painter().rect_filled(rect, 11.0, if *on { p.text } else { p.border });
    let x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, t);
    ui.painter().circle_filled(egui::pos2(x, rect.center().y), 8.0, p.bg);
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn seg(ui: &mut egui::Ui, p: Pal, opts: &[&str], sel: usize) -> Option<usize> {
    let mut out = None;
    Frame::new().fill(p.bubble).corner_radius(10).inner_margin(Margin::same(3)).show(ui, |ui| {
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (i, o) in opts.iter().enumerate() {
                let on = i == sel;
                let b = egui::Button::new(RichText::new(*o).size(13.0).color(if on { p.text } else { p.weak }))
                    .fill(if on { p.bg } else { Color32::TRANSPARENT })
                    .corner_radius(8);
                if ui.add(b).clicked() {
                    out = Some(i);
                }
            }
        });
    });
    out
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.dark = if self.d.follow_system {
            ctx.system_theme().map_or(self.d.dark, |t| t == egui::Theme::Dark)
        } else {
            self.d.dark
        };
        if self.themed != Some(self.dark) {
            apply_theme(ctx, self.dark);
            self.themed = Some(self.dark);
        }
        if (ctx.zoom_factor() - self.d.zoom).abs() > 0.001 {
            ctx.set_zoom_factor(self.d.zoom);
        }
        self.poll();
        let busy = self.setup.lock().unwrap().busy.is_some();
        if self.was_busy && !busy {
            self.refresh_models(ctx); // after an install, Ollama may now be running
        }
        self.was_busy = busy;
        let p = pal(self.dark);
        self.sidebar(ctx, p);
        self.composer(ctx, p);
        self.messages(ctx, p);
        if self.settings_open {
            self.settings(ctx, p);
        }
    }
}

// ---------- helpers ----------

/// Centered column with a max width.
fn column<R>(ui: &mut egui::Ui, max: f32, f: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let w = ui.available_width();
    let inner = (w - 32.0).min(max);
    let pad = (w - inner) / 2.0;
    let sx = ui.spacing().item_spacing.x;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(pad);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.x = sx;
            ui.set_width(inner);
            f(ui)
        })
        .inner
    })
    .inner
}

fn row(ui: &mut egui::Ui, p: Pal, text: &str, sel: bool) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::click());
    if sel || r.hovered() {
        ui.painter().rect_filled(rect, 8.0, if sel { p.border } else { p.bubble });
    }
    ui.painter().text(rect.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, text, FontId::proportional(14.0), p.text);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn msg(ui: &mut egui::Ui, p: Pal, m: &Msg) {
    match m.role {
        Role::User => {
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                let maxw = ui.available_width() * 0.8;
                Frame::new().fill(p.bubble).corner_radius(18).inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
                    ui.set_max_width(maxw);
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.add(egui::Label::new(RichText::new(&m.text).color(p.text)).wrap());
                    });
                });
            });
        }
        Role::Assistant => md(ui, p, &m.text),
        Role::Tool => {
            ui.label(RichText::new(format!("›  {}", m.text)).monospace().size(12.0).color(p.weak));
        }
        Role::Error => {
            ui.label(RichText::new(&m.text).color(p.err));
        }
    }
}

/// Minimal markdown: code fences get a box, heading hashes and bold markers are stripped.
fn md(ui: &mut egui::Ui, p: Pal, text: &str) {
    for (i, part) in text.split("```").enumerate() {
        if i % 2 == 0 {
            let t: Vec<String> = part
                .trim_matches('\n')
                .lines()
                .map(|l| if l.starts_with('#') { l.trim_start_matches('#').trim_start().to_string() } else { l.to_string() })
                .collect();
            let t = t.join("\n").replace("**", "");
            if !t.trim().is_empty() {
                ui.label(RichText::new(t).color(p.text));
            }
        } else {
            let code = part.split_once('\n').map_or(part, |(_, c)| c).trim_end();
            Frame::new().fill(p.code).corner_radius(10).inner_margin(Margin::same(12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(code).monospace().color(p.text));
            });
        }
    }
}

fn bar(ui: &mut egui::Ui, p: Pal, l: &Limit) {
    // a window whose reset time has passed starts again from 0
    let expired = l.reset.is_some_and(|r| r <= now());
    let pct = if expired { Some(0.0) } else { l.pct.or((l.status == "rejected").then_some(100.0)) };
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(&l.label).size(13.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let mut s = match pct {
                Some(x) => format!("{x:.0} % genutzt"),
                None if l.status == "allowed_warning" => "fast erreicht".into(),
                None if l.status == "allowed" => "OK".into(),
                None => "noch keine Daten".into(),
            };
            if let Some(r) = l.reset.filter(|_| !expired) {
                s += &format!("  ·  Reset in {}", until(r));
            }
            ui.label(RichText::new(s).size(12.0).color(p.weak));
        });
    });
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 8.0), Sense::hover());
    ui.painter().rect_filled(rect, 4.0, p.bubble);
    if let Some(x) = pct.filter(|x| *x > 0.0) {
        let mut f = rect;
        f.set_width((rect.width() * (x / 100.0).clamp(0.0, 1.0)).max(8.0));
        ui.painter().rect_filled(f, 4.0, if x >= 90.0 { p.err } else { p.text });
    }
}

fn until(ts: u64) -> String {
    let d = ts.saturating_sub(now());
    let (h, m) = (d / 3600, d % 3600 / 60);
    if d == 0 { "jetzt".into() } else if h >= 24 { format!("{} T {} h", h / 24, h % 24) } else { format!("{h} h {m} min") }
}

fn tok(n: u64) -> String {
    match n {
        0..=999 => n.to_string(),
        1000..=999_999 => format!("{:.1}k", n as f64 / 1e3),
        _ => format!("{:.2}M", n as f64 / 1e6),
    }
}

fn main() -> eframe::Result {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Leaf")
            .with_inner_size([1080.0, 740.0])
            .with_min_inner_size([700.0, 460.0])
            .with_icon(egui::IconData { rgba: include_bytes!("../assets/leaf.rgba").to_vec(), width: 64, height: 64 }),
        ..Default::default()
    };
    eframe::run_native("Leaf", opts, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
