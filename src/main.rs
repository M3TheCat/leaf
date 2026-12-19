#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod backend;
mod store;

use backend::{Ev, Job, Req};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Id, Key, Layout, Margin, Modifiers, RichText,
    Sense, Stroke, TextStyle, Vec2,
};
use std::collections::{HashMap, HashSet};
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
    a: f32, // window opacity 0..1 for the big background panels (1 = opaque)
}

impl Pal {
    /// Colour of a large background surface, faded by the transparency slider.
    fn glass(&self, c: Color32) -> Color32 {
        c.gamma_multiply(self.a)
    }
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
            a: 1.0,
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
            a: 1.0,
        }
    }
}

fn apply_theme(ctx: &egui::Context, dark: bool, a: f32) {
    let p = pal(dark);
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = p.bg.gamma_multiply(a);
    v.window_fill = p.bg; // popups and menus stay readable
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

#[derive(Default)]
struct Local {
    tags: Option<Vec<(String, u64)>>, // installed (name, MB); None = Ollama not reachable
    ps: Vec<(String, u64, u64)>,      // loaded (name, MB, MB on GPU)
    layers: HashMap<String, u32>,
}

struct App {
    d: Data,
    cur: u64, // selected chat id, 0 = new chat
    input: String,
    jobs: HashMap<u64, Job>,
    unread: HashSet<u64>,
    attach: Vec<String>,
    editing: Option<(u64, usize)>,
    v_was_down: bool,
    hw: Arc<Mutex<Option<backend::Hw>>>,
    local: Arc<Mutex<Local>>,
    pulls: Arc<Mutex<HashMap<String, backend::Pull>>>,
    custom: String,
    local_at: f64,
    confirm_del: Option<String>, // (chat, message index) being edited
    search: String,
    models: Arc<Mutex<Option<Vec<String>>>>,
    settings_open: bool,
    tab: usize,
    confirm_clear: bool,
    dark: bool, // effective theme (may follow Windows)
    themed: Option<(bool, u32)>,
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
        // bold face for **markdown**, with the regular fonts as fallback
        let mut bold = vec![];
        if let Ok(b) = std::fs::read(r"C:\Windows\Fonts\segoeuib.ttf") {
            f.font_data.insert("bold".into(), Arc::new(egui::FontData::from_owned(b)));
            bold.push("bold".to_string());
        }
        bold.extend(f.families[&FontFamily::Proportional].iter().cloned());
        f.families.insert(FontFamily::Name("bold".into()), bold);
        cc.egui_ctx.set_fonts(f);
        let d = Data::load();
        let cur = d.chats.first().map_or(0, |c| c.id);
        let app = App { d, cur, input: String::new(), jobs: HashMap::new(), unread: HashSet::new(), attach: vec![], editing: None, search: String::new(), v_was_down: false, hw: Default::default(), local: Default::default(), pulls: Default::default(), custom: String::new(), local_at: -100.0, confirm_del: None, models: Default::default(), settings_open: false, tab: 0, confirm_clear: false, dark: false, themed: None, focused: false, setup: Default::default(), was_busy: false };
        let mut app = app;
        // test switch: --tab N opens the settings on page N
        if let Some(t) = std::env::args().skip_while(|a| a != "--tab").nth(1).and_then(|t| t.parse().ok()) {
            app.settings_open = true;
            app.tab = t;
        }
        app.refresh_models(&cc.egui_ctx);
        backend::check(app.setup.clone(), cc.egui_ctx.clone());
        app
    }

    fn refresh_models(&self, ctx: &egui::Context) {
        let m = self.models.clone();
        let url = self.d.ollama_url.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            backend::ensure_ollama(&url);
            *m.lock().unwrap() = backend::ollama_models(&url);
            ctx.request_repaint();
        });
    }

    /// Reads hardware, installed and loaded models in the background.
    fn refresh_local(&mut self, ctx: &egui::Context) {
        self.local_at = ctx.input(|i| i.time);
        let (hw, local, url, ctx) = (self.hw.clone(), self.local.clone(), self.d.ollama_url.clone(), ctx.clone());
        let models = self.models.clone();
        std::thread::spawn(move || {
            *hw.lock().unwrap() = Some(backend::hardware());
            backend::ensure_ollama(&url);
            let tags = backend::ollama_tags(&url);
            let ps = backend::ollama_ps(&url);
            let known: Vec<String> = local.lock().unwrap().layers.keys().cloned().collect();
            let mut layers = HashMap::new();
            for (n, _) in tags.iter().flatten().filter(|(n, _)| !known.contains(n)) {
                if let Some(l) = backend::ollama_layers(&url, n) {
                    layers.insert(n.clone(), l);
                }
            }
            *models.lock().unwrap() = tags.as_ref().map(|t| t.iter().map(|x| x.0.clone()).collect());
            let mut g = local.lock().unwrap();
            g.tags = tags;
            g.ps = ps;
            g.layers.extend(layers);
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
        if text.is_empty() && self.attach.is_empty() {
            return;
        }
        if self.jobs.contains_key(&self.cur) {
            return;
        }
        // editing an earlier message: drop it and everything after, start a fresh CLI session
        if let Some((cid, at)) = self.editing.take() {
            if let Some(c) = self.d.chats.iter_mut().find(|c| c.id == cid && c.id == self.cur) {
                c.msgs.truncate(at);
                c.session = None;
            }
        }
        let files = std::mem::take(&mut self.attach);
        self.input.clear();
        self.send_text(text, files, ctx);
    }

    fn send_text(&mut self, text: String, files: Vec<String>, ctx: &egui::Context) {
        if self.idx().is_none() {
            let id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
            self.d.chats.insert(0, Chat { id, model: self.d.last.clone(), dir: self.d.dir.clone(), ..Default::default() });
            self.cur = id;
        }
        let i = self.idx().unwrap();
        let c = &mut self.d.chats[i];
        let history: Vec<(bool, String)> = c
            .msgs
            .iter()
            .filter_map(|m| match m.role {
                Role::User => Some((true, m.text.clone())),
                Role::Assistant => Some((false, m.text.clone())),
                _ => None,
            })
            .collect();
        if c.title.is_empty() {
            let first = text.lines().next().unwrap_or("").to_string();
            let first = if first.is_empty() { files.first().map(|f| file_name(f)).unwrap_or_default() } else { first };
            c.title = backend::trunc(&first, 40);
        }
        c.msgs.push(Msg { files: files.clone(), ..Msg::new(Role::User, text.clone()) });
        // a CLI without a session (new model, edited or regenerated turn) gets the earlier turns as context
        let mut prompt = text;
        if c.model.p != Provider::Ollama && c.session.is_none() && !history.is_empty() {
            let mut t = String::new();
            for (u, m) in &history {
                t += &format!("{}: {}\n\n", if *u { "Nutzer" } else { "Assistent" }, m);
            }
            let t: String = t.chars().rev().take(30000).collect::<Vec<_>>().into_iter().rev().collect();
            prompt = format!("Bisheriger Verlauf dieses Chats:\n\n{t}---\nNeue Nachricht:\n{prompt}");
        }
        let req = Req {
            provider: c.model.p,
            model: c.model.m.clone(),
            prompt,
            dir: c.dir.clone(),
            session: c.session.clone(),
            auto: self.d.auto,
            history,
            ollama: self.d.ollama_url.clone(),
            num_gpu: if c.model.p == Provider::Ollama { self.d.gpu_layers.get(&c.model.m).copied() } else { None },
            files,
        };
        self.jobs.insert(c.id, backend::start(req, ctx.clone()));
        self.d.save();
    }

    /// Re-run the last user message of the current chat.
    fn regenerate(&mut self, ctx: &egui::Context) {
        let Some(i) = self.idx() else { return };
        if self.jobs.contains_key(&self.cur) {
            return;
        }
        let c = &mut self.d.chats[i];
        let Some(at) = c.msgs.iter().rposition(|m| m.role == Role::User) else { return };
        let m = c.msgs[at].clone();
        c.msgs.truncate(at);
        c.session = None;
        self.send_text(m.text, m.files, ctx);
    }

    fn stop(&mut self, id: u64) {
        if let Some(j) = self.jobs.remove(&id) {
            j.stop();
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let ids: Vec<u64> = self.jobs.keys().copied().collect();
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        for cid in ids {
            let evs: Vec<Ev> = self.jobs[&cid].rx.try_iter().collect();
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
                                _ => c.msgs.push(Msg::new(Role::Assistant, t)),
                            },
                            Ev::Tool(t, d) => c.msgs.push(Msg { detail: d, ..Msg::new(Role::Tool, t) }),
                            Ev::ToolOut(o) => {
                                if let Some(m) = c.msgs.iter_mut().rev().find(|m| m.role == Role::Tool) {
                                    if !m.detail.is_empty() {
                                        m.detail.push_str("\n\n");
                                    }
                                    m.detail.push_str(&o);
                                }
                            }
                            Ev::Error(e) => c.msgs.push(Msg::new(Role::Error, e)),
                            Ev::Session(s) => c.session = Some(s),
                            _ => {}
                        }
                    }
                }
            }
            if done {
                self.jobs.remove(&cid);
                if cid != self.cur || !focused {
                    self.unread.insert(cid);
                }
                if !focused && self.d.notify {
                    let c = self.d.chats.iter().find(|c| c.id == cid);
                    let title = c.map_or(String::new(), |c| c.title.clone());
                    let failed = c.and_then(|c| c.msgs.last()).is_some_and(|m| m.role == Role::Error);
                    backend::notify(if failed { "Leaf – Fehler" } else { "Leaf – fertig" }, &title);
                    ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
                }
                self.d.save();
            }
        }
    }

    fn export(&self, id: u64) {
        let Some(c) = self.d.chats.iter().find(|c| c.id == id) else { return };
        let name: String = c.title.chars().map(|ch| if "\\/:*?\"<>|".contains(ch) { '_' } else { ch }).collect();
        let Some(path) = rfd::FileDialog::new().set_file_name(format!("{}.md", name.trim())).add_filter("Markdown", &["md"]).save_file() else {
            return;
        };
        let mut out = format!("# {}\n\n_{} · {}_\n\n", c.title, c.model.label(), c.dir);
        for m in &c.msgs {
            match m.role {
                Role::User => {
                    out += &format!("**Du:**\n\n{}\n\n", m.text);
                    for f in &m.files {
                        out += &format!("- 📎 `{f}`\n");
                    }
                }
                Role::Assistant => out += &format!("**{}:**\n\n{}\n\n", c.model.label(), m.text),
                Role::Tool => out += &format!("> › `{}`\n\n", m.text),
                Role::Error => out += &format!("> ⚠ {}\n\n", m.text),
            }
        }
        let _ = std::fs::write(path, out);
    }

    fn add_files(&mut self, paths: impl IntoIterator<Item = String>) {
        for p in paths {
            if !self.attach.contains(&p) {
                self.attach.push(p);
            }
        }
    }

    /// Ctrl+V: files copied in Explorer or an image in the clipboard become attachments.
    fn paste_clipboard(&mut self) {
        let Ok(mut cb) = arboard::Clipboard::new() else { return };
        if let Ok(list) = cb.get().file_list() {
            if !list.is_empty() {
                self.add_files(list.into_iter().map(|p| p.to_string_lossy().into_owned()));
                return;
            }
        }
        if let Ok(img) = cb.get_image() {
            let dir = std::path::PathBuf::from(std::env::var("APPDATA").unwrap_or(".".into())).join("Leaf").join("paste");
            let _ = std::fs::create_dir_all(&dir);
            let path = dir.join(format!("bild-{}.png", now_ms()));
            if save_png(&path, img.width as u32, img.height as u32, &img.bytes).is_ok() {
                self.add_files([path.to_string_lossy().into_owned()]);
            }
        }
    }

    // ---------- UI ----------

    fn sidebar(&mut self, ctx: &egui::Context, p: Pal) {
        let frame = Frame::new().fill(p.glass(p.side)).inner_margin(Margin::same(12));
        egui::SidePanel::left("side").exact_width(240.0).resizable(false).frame(frame).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("🍃").size(20.0).color(LEAF));
                ui.label(RichText::new("Leaf").size(18.0).strong());
            });
            ui.add_space(14.0);
            if row(ui, p, "+   Neuer Chat", false).clicked() {
                self.cur = 0;
                self.input.clear();
                self.editing = None;
            }
            ui.add_space(8.0);
            Frame::new().fill(p.bubble).corner_radius(8).inner_margin(Margin::symmetric(8, 5)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("🔍").size(12.0).color(p.weak));
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.search)
                            .frame(false)
                            .hint_text(RichText::new("Chats durchsuchen").color(p.weak))
                            .desired_width(ui.available_width() - 22.0),
                    );
                    if !self.search.is_empty() && ui.small_button("✕").clicked() {
                        self.search.clear();
                    }
                    if r.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                        self.search.clear();
                    }
                });
            });
            ui.add_space(8.0);
            ui.label(RichText::new("Chats").small().color(p.weak));
            let q = self.search.trim().to_lowercase();
            let (mut pick, mut del, mut exp) = (None, None, None);
            egui::ScrollArea::vertical().max_height((ui.available_height() - 80.0).max(50.0)).show(ui, |ui| {
                let mut shown = 0;
                for c in &self.d.chats {
                    let hit = q.is_empty() || c.title.to_lowercase().contains(&q) || c.msgs.iter().any(|m| m.text.to_lowercase().contains(&q));
                    if !hit {
                        continue;
                    }
                    shown += 1;
                    let r = row(ui, p, &backend::trunc(&c.title, 22), c.id == self.cur);
                    // status dot: running (pulsing) or finished but not yet seen
                    let dot = r.rect.right_center() - Vec2::new(40.0, 0.0);
                    if self.jobs.contains_key(&c.id) {
                        let t = ui.input(|i| i.time) as f32;
                        let a = 0.45 + 0.55 * (t * 4.0).sin().abs();
                        ui.painter().circle_filled(dot, 4.0, LEAF.gamma_multiply(a));
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
                    } else if self.unread.contains(&c.id) {
                        ui.painter().circle_filled(dot, 4.0, LEAF);
                    }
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
                        if ui.button("Als Markdown exportieren …").clicked() {
                            exp = Some(c.id);
                            ui.close();
                        }
                        if ui.button("Löschen").clicked() {
                            del = Some(c.id);
                            ui.close();
                        }
                    });
                }
                if shown == 0 && !q.is_empty() {
                    ui.label(RichText::new("Keine Treffer").small().color(p.weak));
                }
            });
            if let Some(id) = pick {
                self.cur = id;
                self.editing = None;
            }
            if let Some(id) = exp {
                self.export(id);
            }
            if let Some(id) = del {
                self.stop(id);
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
        let frame = Frame::new().fill(p.glass(p.bg)).inner_margin(Margin { left: 0, right: 0, top: 6, bottom: 18 });
        egui::TopBottomPanel::bottom("composer").frame(frame).show_separator_line(false).show(ctx, |ui| {
            let (mut do_send, mut do_stop, mut do_paste) = (false, false, false);
            column(ui, WIDTH, |ui| {
                if self.editing.is_some_and(|(c, _)| c == self.cur) {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("✎ Nachricht bearbeiten – Senden ersetzt sie und alles danach").small().color(p.weak));
                        if ui.small_button("Abbrechen").clicked() {
                            self.editing = None;
                            self.input.clear();
                        }
                    });
                    ui.add_space(4.0);
                }
                Frame::new()
                    .fill(p.input.gamma_multiply(p.a.max(0.45))) // keep the input box visible
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .corner_radius(22)
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        if !self.attach.is_empty() {
                            let mut rm = None;
                            ui.horizontal_wrapped(|ui| {
                                for (i, f) in self.attach.iter().enumerate() {
                                    if chip(ui, p, f, true) {
                                        rm = Some(i);
                                    }
                                }
                            });
                            if let Some(i) = rm {
                                self.attach.remove(i);
                            }
                            ui.add_space(6.0);
                        }
                        let id = Id::new("input");
                        if !self.focused {
                            ui.memory_mut(|m| m.request_focus(id));
                            self.focused = true;
                        }
                        let has_focus = ui.memory(|m| m.has_focus(id));
                        if has_focus && ui.input_mut(|i| i.consume_key(if self.d.enter_send { Modifiers::NONE } else { Modifiers::COMMAND }, Key::Enter)) {
                            do_send = true;
                        }
                        // Ctrl+V without text in the clipboard (image or files) -> attachment
                        // (egui drops Ctrl+V entirely when the clipboard holds no text, so ask Windows directly)
                        let v_down = ctrl_v_down();
                        if has_focus && v_down && !self.v_was_down {
                            do_paste = !ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(t) if !t.is_empty())));
                        }
                        self.v_was_down = v_down;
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
                            let b = egui::Button::new(RichText::new("+").size(16.0).color(p.weak)).corner_radius(12);
                            if ui.add(b).on_hover_text("Dateien anhängen (auch per Drag & Drop oder Strg+V)").clicked() {
                                if let Some(f) = rfd::FileDialog::new().set_directory(self.dir()).pick_files() {
                                    self.add_files(f.into_iter().map(|p| p.to_string_lossy().into_owned()));
                                }
                            }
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
                                let running = self.jobs.contains_key(&self.cur);
                                let (rect, r) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
                                let active = running || !self.input.trim().is_empty() || !self.attach.is_empty();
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
            if do_paste {
                self.paste_clipboard();
            }
            if do_stop {
                self.stop(self.cur);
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
                        ui.label(RichText::new("Noch keine Modelle installiert").small().color(p.weak));
                    }
                    None => {
                        ui.label(RichText::new("Ollama nicht erreichbar").small().color(p.weak));
                    }
                }
                ui.horizontal(|ui| {
                    if ui.small_button("↻ Aktualisieren").clicked() {
                        self.refresh_models(ui.ctx());
                    }
                    if ui.small_button("⬇ Modelle verwalten …").clicked() {
                        self.settings_open = true;
                        self.tab = 3;
                    }
                });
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
        egui::CentralPanel::default().frame(Frame::new().fill(p.glass(p.bg))).show(ctx, |ui| {
            // drag & drop: overlay while hovering, attach on drop
            let (hovering, dropped) = ui.input(|i| {
                (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect::<Vec<_>>())
            });
            if !dropped.is_empty() {
                self.add_files(dropped.into_iter().map(|p| p.to_string_lossy().into_owned()));
            }
            if hovering {
                let r = ui.max_rect().shrink(16.0);
                ui.painter().rect_filled(r, 16.0, p.bubble.gamma_multiply(0.9));
                ui.painter().rect_stroke(r, 16.0, Stroke::new(2.0_f32, LEAF), egui::StrokeKind::Inside);
                ui.painter().text(r.center(), Align2::CENTER_CENTER, "Dateien hier ablegen", FontId::proportional(20.0), p.text);
            }
            if ui.input(|i| i.viewport().focused.unwrap_or(true)) {
                self.unread.remove(&self.cur);
            }
            let running = self.jobs.contains_key(&self.cur);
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
            let last_ai = c.msgs.iter().rposition(|m| m.role == Role::Assistant);
            let last_user = c.msgs.iter().rposition(|m| m.role == Role::User);
            let mut act = None;
            egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink(false).show(ui, |ui| {
                ui.add_space(28.0);
                column(ui, WIDTH, |ui| {
                    for (i, m) in c.msgs.iter().enumerate() {
                        if !self.d.show_tools && m.role == Role::Tool {
                            continue;
                        }
                        let can_regen = !running && last_ai == Some(i) && last_user.is_some_and(|u| u < i);
                        if let Some(a) = msg(ui, p, m, i, !running, can_regen) {
                            act = Some(a);
                        }
                        ui.add_space(14.0);
                    }
                    if running {
                        ui.add(egui::Spinner::new().size(16.0).color(p.weak));
                    }
                });
                ui.add_space(20.0);
            });
            match act {
                Some(Action::Copy(t)) => ui.ctx().copy_text(t),
                Some(Action::Regen) => self.regenerate(ui.ctx()),
                Some(Action::Edit(i)) => {
                    let m = self.d.chats[self.idx().unwrap()].msgs[i].clone();
                    self.input = m.text;
                    self.attach = m.files;
                    self.editing = Some((self.cur, i));
                    self.focused = false;
                }
                Some(Action::Open(path)) => open_path(&path),
                None => {}
            }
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
                    for (i, t) in ["Allgemein", "Darstellung", "Konten", "Lokale Modelle", "Usage"].into_iter().enumerate() {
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
                        3 => self.tab_local(ui, p),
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
            for (_, j) in self.jobs.drain() {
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
        item(ui, p, "Transparenz", "Macht das Fenster durchsichtig. 0 % = normal, 100 % = nur Text und Eingabefeld bleiben sichtbar.", |ui| {
            ui.add(egui::Slider::new(&mut self.d.transparency, 0..=100).suffix(" %").trailing_fill(true));
        });
        item(ui, p, "Arbeitsschritte anzeigen", "Zeigt Befehle und Dateiänderungen der Modelle im Chat.", |ui| {
            switch(ui, p, &mut self.d.show_tools);
        });
        item(ui, p, "Benachrichtigungen", "Windows-Meldung, wenn eine Antwort fertig ist und Leaf nicht im Vordergrund liegt.", |ui| {
            switch(ui, p, &mut self.d.notify);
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

    fn tab_local(&mut self, ui: &mut egui::Ui, p: Pal) {
        head(ui, "Lokale Modelle");
        let now = ui.input(|i| i.time);
        // refresh every 3 s while this page is open (loaded models, VRAM use, finished downloads)
        if now - self.local_at > 3.0 {
            self.refresh_local(ui.ctx());
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
        let hw = self.hw.lock().unwrap().clone().unwrap_or_default();
        let (tags, ps, layers) = {
            let l = self.local.lock().unwrap();
            (l.tags.clone(), l.ps.clone(), l.layers.clone())
        };
        let url = self.d.ollama_url.clone();
        let gb = |mb: u64| format!("{:.1} GB", mb as f64 / 1024.0);
        let (green, yellow) = if self.dark { (hex(0x4ade80), hex(0xfacc15)) } else { (hex(0x15803d), hex(0xa16207)) };

        // --- hardware ---
        card(ui, p, |ui| {
            if hw.gpu.is_empty() {
                ui.label(RichText::new("Keine NVIDIA-GPU gefunden – Modelle laufen im Arbeitsspeicher (CPU).").size(13.0));
            } else {
                ui.label(RichText::new(format!("🎮  {}", hw.gpu)).size(13.0).strong());
                mem_bar(ui, p, "Grafikspeicher (VRAM)", hw.vram_used, hw.vram_total, LEAF);
            }
            mem_bar(ui, p, "Arbeitsspeicher (RAM)", hw.ram_total.saturating_sub(hw.ram_free), hw.ram_total, p.weak);
            ui.label(
                RichText::new("Wie bei Magnitude: Was in den Grafikspeicher passt, läuft dort (schnell), der Rest im RAM (langsamer). Pro Modell einstellbar.")
                    .small()
                    .color(p.weak),
            );
        });
        ui.add_space(10.0);

        let Some(tags) = tags else {
            ui.label(RichText::new("Ollama ist nicht erreichbar. Unter „Konten“ installieren oder Ollama starten.").color(p.err));
            return;
        };

        // --- loaded right now ---
        if !ps.is_empty() {
            ui.label(RichText::new("Gerade geladen").size(14.0).strong());
            for (name, size, vram) in &ps {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(name).size(13.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("Entladen").clicked() {
                            let (u, n) = (url.clone(), name.clone());
                            std::thread::spawn(move || backend::ollama_unload(&u, &n));
                            self.local_at = -100.0;
                        }
                    });
                });
                split_bar(ui, p, *vram, size.saturating_sub(*vram), &gb);
            }
            ui.add_space(10.0);
        }

        // --- installed ---
        ui.label(RichText::new("Installiert").size(14.0).strong());
        if tags.is_empty() {
            ui.label(RichText::new("Noch keine. Unten eins herunterladen.").small().color(p.weak));
        }
        let mut changed: Option<(String, Option<i64>)> = None;
        let mut del = None;
        let mut load = None;
        for (name, size) in &tags {
            card(ui, p, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(name).size(14.0).strong());
                    ui.label(RichText::new(gb(*size)).small().color(p.weak));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.confirm_del.as_deref() == Some(name) {
                            let b = egui::Button::new(RichText::new("Wirklich löschen").size(12.0).color(Color32::WHITE)).fill(p.err);
                            if ui.add(b).clicked() {
                                del = Some(name.clone());
                            }
                        } else if ui.small_button("Löschen").clicked() {
                            self.confirm_del = Some(name.clone());
                        }
                        if ui.small_button("Laden").on_hover_text("Jetzt in den Speicher laden, um die echte Verteilung zu sehen").clicked() {
                            load = Some(name.clone());
                        }
                    });
                });
                let total = layers.get(name).copied().unwrap_or(0);
                let cur = self.d.gpu_layers.get(name).copied();
                let sel = match cur {
                    None => 0,
                    Some(0) => 2,
                    Some(n) if total > 0 && n >= total as i64 => 1,
                    Some(_) => 3,
                };
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Verteilung").size(13.0));
                    if let Some(i) = seg(ui, p, &["Auto", "Alles GPU", "Nur CPU", "Manuell"], sel) {
                        let v = match i {
                            0 => None,
                            1 => Some(total.max(999) as i64),
                            2 => Some(0),
                            _ => Some((total as i64 / 2).max(1)),
                        };
                        changed = Some((name.clone(), v));
                    }
                });
                if sel == 3 && total > 0 {
                    let mut n = cur.unwrap_or(1).clamp(0, total as i64);
                    let r = ui.add(egui::Slider::new(&mut n, 0..=total as i64).text(format!("von {total} Layern auf der GPU")));
                    if r.drag_stopped() || (r.changed() && !r.dragged()) {
                        changed = Some((name.clone(), Some(n)));
                    } else if r.changed() {
                        self.d.gpu_layers.insert(name.clone(), n);
                    }
                }
                // expected split for this setting
                let (g, r) = match (cur, total) {
                    (Some(0), _) => (0, *size),
                    (Some(n), t) if t > 0 && n < t as i64 => {
                        let g = *size * n as u64 / t as u64;
                        (g, size - g)
                    }
                    (Some(_), _) => (*size, 0),
                    (None, _) => {
                        let (g, r, _) = backend::plan(*size, &hw);
                        let f = *size as f64 / (g + r).max(1) as f64;
                        ((g as f64 * f) as u64, (r as f64 * f) as u64)
                    }
                };
                let loaded = ps.iter().find(|x| &x.0 == name);
                let label = if loaded.is_some() { "Geladen" } else { "Erwartet" };
                ui.label(RichText::new(label).small().color(p.weak));
                match loaded {
                    Some((_, sz, vr)) => split_bar(ui, p, *vr, sz.saturating_sub(*vr), &gb),
                    None => split_bar(ui, p, g, r, &gb),
                }
                if cur.is_some_and(|n| n > 0) && hw.gpu.is_empty() {
                    ui.label(RichText::new("Keine NVIDIA-GPU erkannt – GPU-Einstellung wirkt evtl. nicht.").small().color(yellow));
                }
            });
            ui.add_space(6.0);
        }
        if let Some((name, v)) = changed {
            match v {
                Some(n) => self.d.gpu_layers.insert(name.clone(), n),
                None => self.d.gpu_layers.remove(&name),
            };
            self.d.save();
            // reload with the new placement on the next request
            let u = url.clone();
            std::thread::spawn(move || backend::ollama_unload(&u, &name));
            self.local_at = now - 2.0;
        }
        if let Some(name) = load {
            let (u, ng) = (url.clone(), self.d.gpu_layers.get(&name).copied());
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                backend::ollama_load(&u, &name, ng);
                ctx.request_repaint();
            });
            self.local_at = now - 1.0;
        }
        if let Some(name) = del {
            let _ = backend::ollama_delete(&url, &name);
            self.d.gpu_layers.remove(&name);
            self.confirm_del = None;
            self.local.lock().unwrap().tags.as_mut().map(|t| t.retain(|x| x.0 != name));
            self.refresh_local(ui.ctx());
        }
        ui.add_space(10.0);

        // --- catalogue ---
        ui.label(RichText::new("Modelle herunterladen").size(14.0).strong());
        ui.label(RichText::new("Größen gelten für die Standard-Version (Q4). Bewertung für deinen PC:").small().color(p.weak));
        ui.add_space(4.0);
        // recommended = largest model of each family that fits completely into the GPU
        let mut best: HashMap<&str, &str> = HashMap::new();
        for m in backend::CATALOG {
            let (_, r, _) = backend::plan(m.size, &hw);
            if r == 0 && !hw.gpu.is_empty() {
                best.insert(m.family, m.tag);
            }
        }
        let pulls = self.pulls.lock().unwrap().clone();
        let mut start = None;
        let mut fam = "";
        for m in backend::CATALOG {
            if m.family != fam {
                fam = m.family;
                ui.add_space(6.0);
                ui.label(RichText::new(fam).small().color(p.weak));
            }
            let installed = tags.iter().any(|(n, _)| n == m.tag || n == &format!("{}:latest", m.tag));
            let (g, r, f) = backend::plan(m.size, &hw);
            let ok = f != backend::Fit::TooBig;
            let pct = g * 100 / (g + r).max(1);
            let (fit, col) = if f == backend::Fit::TooBig {
                ("Zu groß für diesen PC".to_string(), p.err)
            } else if f == backend::Fit::FreeRam {
                (format!("{pct} % GPU, Rest RAM – passt nur, wenn du RAM freimachst (andere Programme schließen)"), yellow)
            } else if r == 0 && !hw.gpu.is_empty() {
                ("Komplett auf GPU – schnell".to_string(), green)
            } else if hw.gpu.is_empty() {
                ("Nur CPU – langsam".to_string(), yellow)
            } else {
                (format!("{pct} % GPU, Rest RAM – langsamer"), yellow)
            };
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width() - 150.0).max(150.0));
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(m.tag).size(13.5).strong());
                        ui.label(RichText::new(gb(m.size)).small().color(p.weak));
                        if best.get(m.family) == Some(&m.tag) {
                            Frame::new().fill(LEAF).corner_radius(6).inner_margin(Margin::symmetric(6, 1)).show(ui, |ui| {
                                ui.label(RichText::new("Empfohlen").size(11.0).color(Color32::WHITE));
                            });
                        }
                    });
                    ui.label(RichText::new(m.desc).small().color(p.weak));
                    ui.label(RichText::new(format!("●  {fit}")).small().color(col));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    pull_control(ui, p, m.tag, installed, pulls.get(m.tag), &mut start, ok);
                });
            });
            ui.add_space(4.0);
        }
        ui.add_space(10.0);
        ui.label(RichText::new("Anderes Modell").size(14.0).strong());
        ui.label(RichText::new("Name aus ollama.com/library oder hf.co/<nutzer>/<repo>:<quant>").small().color(p.weak));
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.custom).hint_text("z. B. qwen3:1.7b").desired_width(240.0));
            let name = self.custom.trim().to_string();
            if ui.add_enabled(!name.is_empty() && !pulls.get(&name).is_some_and(|x| !x.finished && x.error.is_none()), egui::Button::new("Herunterladen")).clicked() {
                start = Some(name);
            }
        });
        for (name, st) in &pulls {
            if backend::CATALOG.iter().any(|m| m.tag == name) {
                continue;
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).size(13.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let inst = tags.iter().any(|(n, _)| n == name);
                    pull_control(ui, p, name, inst, Some(st), &mut start, true);
                });
            });
        }
        if let Some(name) = start {
            backend::ollama_pull(url.clone(), name, self.pulls.clone(), ui.ctx().clone());
        }
        // finished downloads: refresh lists once, then forget them
        let done: Vec<String> = pulls.iter().filter(|(_, s)| s.finished).map(|(n, _)| n.clone()).collect();
        if !done.is_empty() {
            let mut g = self.pulls.lock().unwrap();
            for n in &done {
                g.remove(n);
            }
            drop(g);
            self.refresh_local(ui.ctx());
            self.refresh_models(ui.ctx());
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

fn card(ui: &mut egui::Ui, p: Pal, f: impl FnOnce(&mut egui::Ui)) {
    Frame::new().fill(p.bubble).corner_radius(10).inner_margin(Margin::same(10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        f(ui);
    });
}

fn mem_bar(ui: &mut egui::Ui, p: Pal, label: &str, used: u64, total: u64, col: Color32) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(12.5));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(format!("{:.1} / {:.1} GB belegt", used as f64 / 1024.0, total as f64 / 1024.0)).size(12.0).color(p.weak));
        });
    });
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 8.0), Sense::hover());
    ui.painter().rect_filled(rect, 4.0, p.border);
    if total > 0 {
        let mut f = rect;
        f.set_width(rect.width() * (used as f32 / total as f32).clamp(0.0, 1.0));
        ui.painter().rect_filled(f, 4.0, col);
    }
}

/// Two-colour bar: part on the GPU (green) and part in RAM (grey), with labels.
fn split_bar(ui: &mut egui::Ui, p: Pal, gpu: u64, ram: u64, gb: &dyn Fn(u64) -> String) {
    let total = (gpu + ram).max(1);
    let pct = gpu * 100 / total;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 10.0), Sense::hover());
    ui.painter().rect_filled(rect, 5.0, p.weak);
    let mut g = rect;
    g.set_width(rect.width() * gpu as f32 / total as f32);
    if gpu > 0 {
        ui.painter().rect_filled(g, 5.0, LEAF);
    }
    let txt = match (gpu, ram) {
        (_, 0) => format!("100 % GPU · {}", gb(gpu)),
        (0, _) => format!("100 % RAM (CPU) · {}", gb(ram)),
        _ => format!("{pct} % GPU ({})  ·  {} % RAM ({})", gb(gpu), 100 - pct, gb(ram)),
    };
    ui.label(RichText::new(txt).size(11.5).color(p.weak));
}

/// Download button, progress bar with cancel, or "installed" mark.
fn pull_control(ui: &mut egui::Ui, p: Pal, tag: &str, installed: bool, st: Option<&backend::Pull>, start: &mut Option<String>, ok: bool) {
    match st {
        Some(s) if s.error.is_none() && !s.finished => {
            if ui.small_button("✕").on_hover_text("Abbrechen").clicked() {
                s.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            let f = if s.total > 0 { s.done as f32 / s.total as f32 } else { 0.0 };
            let txt = if s.total > 0 { format!("{:.0} %", f * 100.0) } else { backend::trunc(&s.status, 14) };
            ui.add(egui::ProgressBar::new(f).desired_width(100.0).text(txt));
        }
        Some(s) if s.error.is_some() => {
            if ui.small_button("Nochmal").clicked() {
                *start = Some(tag.to_string());
            }
            ui.label(RichText::new(backend::trunc(s.error.as_deref().unwrap_or(""), 30)).small().color(p.err))
                .on_hover_text(s.error.clone().unwrap_or_default());
        }
        _ if installed => {
            ui.label(RichText::new("✓ Installiert").small().color(LEAF));
        }
        _ => {
            let b = egui::Button::new(RichText::new("⬇ Herunterladen").size(12.5));
            if ui.add_enabled(ok, b).clicked() {
                *start = Some(tag.to_string());
            }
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
    /// Fully transparent clear colour; the panels paint their own (fadeable) backgrounds.
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.dark = if self.d.follow_system {
            ctx.system_theme().map_or(self.d.dark, |t| t == egui::Theme::Dark)
        } else {
            self.d.dark
        };
        let a = 1.0 - self.d.transparency.min(100) as f32 / 100.0;
        if self.themed != Some((self.dark, self.d.transparency)) {
            apply_theme(ctx, self.dark, a);
            self.themed = Some((self.dark, self.d.transparency));
        }
        if (ctx.zoom_factor() - self.d.zoom).abs() > 0.001 {
            ctx.set_zoom_factor(self.d.zoom);
        }
        self.poll(ctx);
        let busy = self.setup.lock().unwrap().busy.is_some();
        if self.was_busy && !busy {
            self.refresh_models(ctx); // after an install, Ollama may now be running
        }
        self.was_busy = busy;
        let mut p = pal(self.dark);
        p.a = a;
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

enum Action {
    Copy(String),
    Regen,
    Edit(usize),
    Open(String),
}

fn msg(ui: &mut egui::Ui, p: Pal, m: &Msg, i: usize, can_edit: bool, can_regen: bool) -> Option<Action> {
    let mut act = None;
    match m.role {
        Role::User => {
            let r = ui
                .with_layout(Layout::right_to_left(Align::Min), |ui| {
                    let maxw = ui.available_width() * 0.8;
                    Frame::new().fill(p.bubble).corner_radius(18).inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
                        // measure the text so short messages get short bubbles (egui otherwise fills maxw)
                        let tw = ui.fonts_mut(|f| f.layout(m.text.clone(), FontId::proportional(15.0), p.text, maxw).size().x);
                        let w = if m.files.is_empty() { tw.ceil() + 1.0 } else { maxw };
                        ui.set_max_width(w);
                        ui.set_min_width(w);
                        ui.vertical(|ui| {
                            if !m.files.is_empty() {
                                ui.horizontal_wrapped(|ui| {
                                    for f in &m.files {
                                        if chip(ui, p, f, false) {
                                            act = Some(Action::Open(f.clone()));
                                        }
                                    }
                                });
                            }
                            if !m.text.is_empty() {
                                ui.add(egui::Label::new(RichText::new(&m.text).color(p.text)).wrap());
                            }
                        });
                    });
                })
                .response;
            // small actions under the bubble, visible on hover
            let hovered = ui.rect_contains_pointer(r.rect.expand2(Vec2::new(0.0, 22.0)));
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                ui.set_height(20.0);
                if hovered {
                    if tiny(ui, p, "⧉", "Kopieren") {
                        act = Some(Action::Copy(m.text.clone()));
                    }
                    if can_edit && tiny(ui, p, "✎", "Bearbeiten") {
                        act = Some(Action::Edit(i));
                    }
                }
            });
        }
        Role::Assistant => {
            if let Some(a) = md(ui, p, &m.text) {
                act = Some(a);
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if tiny(ui, p, "⧉", "Antwort kopieren") {
                    act = Some(Action::Copy(m.text.clone()));
                }
                if can_regen && tiny(ui, p, "↻", "Neu erzeugen") {
                    act = Some(Action::Regen);
                }
            });
        }
        Role::Tool => tool_card(ui, p, m, i),
        Role::Error => {
            ui.label(RichText::new(&m.text).color(p.err));
        }
    }
    act
}

/// A tool step: one line, expands to show input/output; diffs get red/green lines.
fn tool_card(ui: &mut egui::Ui, p: Pal, m: &Msg, i: usize) {
    let title = RichText::new(format!("›  {}", m.text)).monospace().size(12.0).color(p.weak);
    if m.detail.trim().is_empty() {
        ui.label(title);
        return;
    }
    let id = ui.make_persistent_id(("tool", i, m.text.len()));
    egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false)
        .show_header(ui, |ui| {
            if ui.add(egui::Label::new(title).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                let mut st = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
                st.toggle(ui);
                st.store(ui.ctx());
            }
        })
        .body(|ui| {
            Frame::new().fill(p.code).corner_radius(8).inner_margin(Margin::same(10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    let (add, del) = if ui.visuals().dark_mode { (hex(0x4ade80), hex(0xf87171)) } else { (hex(0x15803d), hex(0xb91c1c)) };
                    let mut job = egui::text::LayoutJob::default();
                    for line in m.detail.lines() {
                        let c = if line.starts_with("+ ") || line.starts_with("+++") {
                            add
                        } else if line.starts_with("- ") || line.starts_with("---") {
                            del
                        } else {
                            p.text
                        };
                        job.append(&format!("{line}\n"), 0.0, egui::TextFormat::simple(FontId::monospace(12.0), c));
                    }
                    ui.add(egui::Label::new(job).selectable(true));
                });
            });
        });
}

fn tiny(ui: &mut egui::Ui, p: Pal, icon: &str, tip: &str) -> bool {
    let b = egui::Button::new(RichText::new(icon).size(13.0).color(p.weak)).frame(false).min_size(Vec2::new(24.0, 20.0));
    ui.add(b).on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Attachment chip; returns true when its ✕ (removable) or the chip itself is clicked.
fn chip(ui: &mut egui::Ui, p: Pal, path: &str, removable: bool) -> bool {
    let icon = if backend::is_image(path) { "🖼" } else { "📄" };
    let mut hit = false;
    Frame::new().fill(p.border).corner_radius(10).inner_margin(Margin::symmetric(8, 3)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let r = ui.add(egui::Label::new(RichText::new(format!("{icon} {}", backend::trunc(&file_name(path), 28))).size(12.0)).sense(Sense::click()));
            let r = r.on_hover_text(path);
            if removable {
                hit = ui.add(egui::Button::new(RichText::new("✕").size(11.0).color(p.weak)).frame(false)).clicked();
            } else {
                hit = r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
            }
        });
    });
    hit
}

// ---------- markdown ----------

/// Markdown renderer: headings, lists, quotes, tables, rules, **bold**, *italic*,
/// `code`, [links](url) and fenced code blocks with syntax colours and a copy button.
fn md(ui: &mut egui::Ui, p: Pal, text: &str) -> Option<Action> {
    let mut act = None;
    for (i, part) in text.split("```").enumerate() {
        if i % 2 == 1 {
            let (lang, code) = part.split_once('\n').unwrap_or(("", part));
            if code_block(ui, p, lang.trim(), code.trim_end()) {
                act = Some(Action::Copy(code.trim_end().to_string()));
            }
            continue;
        }
        let lines: Vec<&str> = part.trim_matches('\n').lines().collect();
        let mut k = 0;
        let mut para: Vec<&str> = vec![];
        let flush = |ui: &mut egui::Ui, para: &mut Vec<&str>| {
            if !para.is_empty() {
                rich(ui, p, &para.join("\n"), 15.0, false, p.text);
                para.clear();
            }
        };
        while k < lines.len() {
            let raw = lines[k];
            let l = raw.trim_start();
            let indent = (raw.len() - l.len()) as f32 * 5.0;
            if l.is_empty() {
                flush(ui, &mut para);
                ui.add_space(4.0);
            } else if l.starts_with('#') {
                flush(ui, &mut para);
                let n = l.chars().take_while(|c| *c == '#').count();
                let size = match n { 1 => 22.0, 2 => 19.0, 3 => 17.0, _ => 15.5 };
                ui.add_space(6.0);
                rich(ui, p, l[n..].trim(), size, true, p.text);
                ui.add_space(2.0);
            } else if l.chars().all(|c| c == '-' || c == '*' || c == '_') && l.len() >= 3 {
                flush(ui, &mut para);
                ui.separator();
            } else if l.starts_with('|') {
                flush(ui, &mut para);
                let mut rows = vec![];
                while k < lines.len() && lines[k].trim_start().starts_with('|') {
                    let r = lines[k].trim().trim_matches('|');
                    let cells: Vec<String> = r.split('|').map(|c| c.trim().to_string()).collect();
                    if !cells.iter().all(|c| !c.is_empty() && c.chars().all(|ch| ch == '-' || ch == ':')) {
                        rows.push(cells);
                    }
                    k += 1;
                }
                table(ui, p, &rows, k);
                continue;
            } else if let Some(rest) = l.strip_prefix("> ").or(l.strip_prefix(">").filter(|_| l == ">")) {
                flush(ui, &mut para);
                Frame::new().inner_margin(Margin { left: 10, right: 0, top: 2, bottom: 2 }).show(ui, |ui| {
                    let r = rich(ui, p, rest, 15.0, false, p.weak);
                    ui.painter().vline(r.left() - 8.0, r.y_range(), Stroke::new(3.0_f32, p.border));
                });
            } else if let Some((mark, rest)) = list_item(l) {
                flush(ui, &mut para);
                ui.horizontal_top(|ui| {
                    ui.add_space(indent + 4.0);
                    ui.add_sized([18.0, 20.0], egui::Label::new(RichText::new(mark).color(p.weak)));
                    ui.vertical(|ui| {
                        rich(ui, p, rest, 15.0, false, p.text);
                    });
                });
            } else {
                para.push(raw);
            }
            k += 1;
        }
        flush(ui, &mut para);
    }
    act
}

fn list_item(l: &str) -> Option<(String, &str)> {
    for b in ["- ", "* ", "+ "] {
        if let Some(r) = l.strip_prefix(b) {
            if let Some(r2) = r.strip_prefix("[ ] ") {
                return Some(("☐".into(), r2));
            }
            if let Some(r2) = r.strip_prefix("[x] ").or(r.strip_prefix("[X] ")) {
                return Some(("☑".into(), r2));
            }
            return Some(("•".into(), r));
        }
    }
    let d = l.chars().take_while(|c| c.is_ascii_digit()).count();
    if d > 0 && d < 4 {
        let rest = &l[d..];
        if let Some(r) = rest.strip_prefix(". ").or(rest.strip_prefix(") ")) {
            return Some((format!("{}.", &l[..d]), r));
        }
    }
    None
}

fn table(ui: &mut egui::Ui, p: Pal, rows: &[Vec<String>], salt: usize) {
    if rows.is_empty() {
        return;
    }
    Frame::new().stroke(Stroke::new(1.0_f32, p.border)).corner_radius(8).inner_margin(Margin::same(8)).show(ui, |ui| {
        egui::ScrollArea::horizontal().id_salt(("table", salt, rows.len())).show(ui, |ui| {
            egui::Grid::new(("grid", salt, rows.len(), ui.next_auto_id())).striped(true).spacing(Vec2::new(18.0, 6.0)).show(ui, |ui| {
                for (r, row) in rows.iter().enumerate() {
                    for c in row {
                        ui.vertical(|ui| {
                            ui.set_max_width(320.0);
                            rich(ui, p, c, 14.0, r == 0, p.text);
                        });
                    }
                    ui.end_row();
                }
            });
        });
    });
}

/// Renders one block of inline markdown; links are clickable. Returns the drawn rect.
fn rich(ui: &mut egui::Ui, p: Pal, text: &str, size: f32, strong: bool, color: Color32) -> egui::Rect {
    let link_c = if ui.visuals().dark_mode { hex(0x7cc4ff) } else { hex(0x1d63d8) };
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = ui.available_width();
    let mut links: Vec<(std::ops::Range<usize>, String)> = vec![];
    let mut nchars = 0usize;
    let (mut bold, mut ital) = (strong, false);
    let fmt = |bold: bool, ital: bool, code: bool, link: bool| {
        let mut f = egui::TextFormat::simple(if code { FontId::monospace(size * 0.9) } else { FontId::proportional(size) }, if link { link_c } else { color });
        if bold {
            // no bold Segoe face loaded: fake it with a slightly brighter colour + thicker underline-free look
            f.color = if link { link_c } else { ui.visuals().strong_text_color() };
            f.font_id = FontId::new(size, FontFamily::Name("bold".into()));
        }
        f.italics = ital;
        if code {
            f.background = p.code;
        }
        if link {
            f.underline = Stroke::new(1.0_f32, link_c);
        }
        f
    };
    let push = |job: &mut egui::text::LayoutJob, s: &str, f: egui::TextFormat, nchars: &mut usize| {
        if !s.is_empty() {
            job.append(s, 0.0, f);
            *nchars += s.chars().count();
        }
    };
    let mut buf = String::new();
    let cs: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        let rest: String = cs[i..].iter().take(2).collect();
        if cs[i] == '`' {
            if let Some(e) = cs[i + 1..].iter().position(|c| *c == '`') {
                push(&mut job, &buf, fmt(bold, ital, false, false), &mut nchars);
                buf.clear();
                let code: String = cs[i + 1..i + 1 + e].iter().collect();
                push(&mut job, &format!("\u{2009}{code}\u{2009}"), fmt(false, false, true, false), &mut nchars);
                i += e + 2;
                continue;
            }
        }
        if rest == "**" || rest == "__" {
            push(&mut job, &buf, fmt(bold, ital, false, false), &mut nchars);
            buf.clear();
            bold = !bold;
            i += 2;
            continue;
        }
        if cs[i] == '*' && cs.get(i + 1).is_some_and(|c| !c.is_whitespace()) || cs[i] == '*' && ital {
            push(&mut job, &buf, fmt(bold, ital, false, false), &mut nchars);
            buf.clear();
            ital = !ital;
            i += 1;
            continue;
        }
        if cs[i] == '[' {
            let s: String = cs[i..].iter().collect();
            if let Some(close) = s.find("](") {
                if let Some(end) = s[close..].find(')') {
                    let label = &s[1..close];
                    let url = &s[close + 2..close + end];
                    if !label.contains('\n') && !url.contains(' ') {
                        push(&mut job, &buf, fmt(bold, ital, false, false), &mut nchars);
                        buf.clear();
                        let start = nchars;
                        push(&mut job, label, fmt(bold, ital, false, true), &mut nchars);
                        links.push((start..nchars, url.to_string()));
                        i += s[..close + end + 1].chars().count();
                        continue;
                    }
                }
            }
        }
        if (rest == "ht") && cs[i..].iter().take(8).collect::<String>().starts_with("http") {
            let url: String = cs[i..].iter().take_while(|c| !c.is_whitespace() && !matches!(c, ')' | ']' | '>' | '"')).collect();
            if url.starts_with("http://") || url.starts_with("https://") {
                let url = url.trim_end_matches(['.', ',', ';', ':']).to_string();
                push(&mut job, &buf, fmt(bold, ital, false, false), &mut nchars);
                buf.clear();
                let start = nchars;
                push(&mut job, &url, fmt(bold, ital, false, true), &mut nchars);
                i += url.chars().count();
                links.push((start..nchars, url));
                continue;
            }
        }
        buf.push(cs[i]);
        i += 1;
    }
    push(&mut job, &buf, fmt(bold, ital, false, false), &mut nchars);
    let r = ui.add(egui::Label::new(job.clone()).selectable(links.is_empty()).sense(if links.is_empty() { Sense::hover() } else { Sense::click() }));
    if !links.is_empty() {
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        let at = |pos: egui::Pos2| {
            let c = galley.cursor_from_pos(pos - r.rect.min).index;
            links.iter().find(|(rg, _)| rg.contains(&c)).map(|(_, u)| u.clone())
        };
        if let Some(u) = r.hover_pos().and_then(at) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            r.clone().on_hover_text(&u);
            if r.clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(u));
            }
        }
    }
    r.rect
}

/// Fenced code block with syntax colours, language label and copy button. Returns true on copy.
fn code_block(ui: &mut egui::Ui, p: Pal, lang: &str, code: &str) -> bool {
    let mut copy = false;
    Frame::new().fill(p.code).corner_radius(10).inner_margin(Margin::same(12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(if lang.is_empty() { "code" } else { lang }).size(11.0).color(p.weak));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let id = ui.id().with(("copied", code.len(), lang));
                let t = ui.ctx().data(|d| d.get_temp::<f64>(id));
                let now = ui.input(|i| i.time);
                let label = if t.is_some_and(|t| now - t < 1.5) { "✓ Kopiert" } else { "⧉ Kopieren" };
                if ui.add(egui::Button::new(RichText::new(label).size(11.0).color(p.weak)).frame(false)).clicked() {
                    copy = true;
                    ui.ctx().data_mut(|d| d.insert_temp(id, now));
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(1600));
                }
            });
        });
        ui.add_space(2.0);
        let theme = egui_extras::syntax_highlighting::CodeTheme::from_style(ui.style());
        let lang = match lang.to_lowercase().as_str() {
            "" => "txt".to_string(),
            "rust" => "rs".into(),
            "python" => "py".into(),
            "javascript" | "jsx" => "js".into(),
            "typescript" | "tsx" => "ts".into(),
            "powershell" | "ps1" | "pwsh" => "ps1".into(),
            "bash" | "shell" | "sh" | "zsh" => "sh".into(),
            "csharp" | "c#" => "cs".into(),
            "c++" | "cpp" => "cpp".into(),
            "golang" => "go".into(),
            "yml" => "yaml".into(),
            "markdown" => "md".into(),
            l => l.to_string(),
        };
        egui::ScrollArea::horizontal().id_salt(("code", code.len())).show(ui, |ui| {
            let job = egui_extras::syntax_highlighting::highlight(ui.ctx(), ui.style(), &theme, code, &lang);
            ui.add(egui::Label::new(job).selectable(true).extend());
        });
    });
    if copy {
        ui.ctx().copy_text(code.to_string());
    }
    copy
}

#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(key: i32) -> i16;
    fn GetForegroundWindow() -> isize;
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
}

/// True while Ctrl+V is held and a Leaf window is in the foreground.
fn ctrl_v_down() -> bool {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
        pid == std::process::id() && GetAsyncKeyState(0x11) < 0 && GetAsyncKeyState(0x56) < 0
    }
}

fn file_name(path: &str) -> String {
    std::path::Path::new(path).file_name().map_or(path.to_string(), |n| n.to_string_lossy().into_owned())
}

fn open_path(path: &str) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("explorer").arg(path).creation_flags(0x0800_0000).spawn();
}

fn now_ms() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

fn save_png(path: &std::path::Path, w: u32, h: u32, rgba: &[u8]) -> Result<(), String> {
    let f = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut e = png::Encoder::new(std::io::BufWriter::new(f), w, h);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().and_then(|mut w| w.write_image_data(rgba)).map_err(|e| e.to_string())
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
    let args: Vec<String> = std::env::args().collect();
    // test switch: --ask <model> <prompt> [num_gpu] runs one Ollama chat through the normal
    // backend and prints the answer plus the real GPU/RAM split afterwards
    if args.get(1).map(String::as_str) == Some("--ask") {
        let model = args.get(2).cloned().unwrap_or_default();
        let num_gpu = args.get(4).and_then(|n| n.parse().ok());
        let url = backend::OLLAMA_DEFAULT.to_string();
        backend::ollama_unload(&url, &model);
        let req = Req {
            provider: Provider::Ollama,
            model: model.clone(),
            prompt: args.get(3).cloned().unwrap_or_default(),
            dir: ".".into(),
            session: None,
            auto: false,
            history: vec![],
            ollama: url.clone(),
            files: vec![],
            num_gpu,
        };
        let job = backend::start(req, egui::Context::default());
        let mut text = String::new();
        for ev in job.rx.iter() {
            match ev {
                Ev::Text(t, _) => text += &t,
                Ev::Usage(u) => println!("[usage] {} ein, {} aus", u.input, u.output),
                Ev::Error(e) => println!("[fehler] {e}"),
                Ev::Done => break,
                _ => {}
            }
        }
        println!("[antwort] {}", text.trim().replace('\n', " "));
        for (n, size, vram) in backend::ollama_ps(&url) {
            println!("[geladen] {n}: {size} MB gesamt, {vram} MB GPU, {} MB RAM", size - vram);
        }
        return Ok(());
    }
    // test switch: download a model without a window, printing progress
    if args.get(1).map(String::as_str) == Some("--pull") {
        let name = args.get(2).cloned().unwrap_or_default();
        let st: Arc<Mutex<HashMap<String, backend::Pull>>> = Default::default();
        backend::ollama_pull(backend::OLLAMA_DEFAULT.into(), name.clone(), st.clone(), egui::Context::default());
        loop {
            std::thread::sleep(std::time::Duration::from_secs(2));
            let g = st.lock().unwrap();
            let s = &g[&name];
            println!("{} {}/{} MB", s.status, s.done >> 20, s.total >> 20);
            if s.finished || s.error.is_some() {
                println!("{:?}", s.error);
                return Ok(());
            }
        }
    }
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Leaf")
            .with_transparent(true)
            .with_inner_size([1080.0, 740.0])
            .with_min_inner_size([700.0, 460.0])
            .with_icon(egui::IconData { rgba: include_bytes!("../assets/leaf.rgba").to_vec(), width: 64, height: 64 }),
        ..Default::default()
    };
    eframe::run_native("Leaf", opts, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
