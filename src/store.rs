// Persistent data: chats, settings, usage. Stored as JSON in %APPDATA%\Leaf\data.json
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Provider {
    Claude,
    Codex,
    Ollama,
}

impl Provider {
    pub const ALL: [Provider; 3] = [Provider::Claude, Provider::Codex, Provider::Ollama];
    pub fn name(self) -> &'static str {
        match self {
            Provider::Claude => "Claude Code",
            Provider::Codex => "Codex",
            Provider::Ollama => "Ollama (lokal)",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct ModelSel {
    pub p: Provider,
    pub m: String, // empty = CLI default
}

impl Default for ModelSel {
    fn default() -> Self {
        ModelSel { p: Provider::Claude, m: String::new() }
    }
}

impl ModelSel {
    pub fn label(&self) -> String {
        match (self.p, self.m.is_empty()) {
            (Provider::Claude, true) => "Claude Code".into(),
            (Provider::Claude, false) => format!("Claude · {}", cap(&self.m)),
            (Provider::Codex, true) => "Codex".into(),
            (Provider::Codex, false) => format!("Codex · {}", self.m),
            (Provider::Ollama, true) => "Lokales Modell wählen".into(),
            (Provider::Ollama, false) => self.m.clone(),
        }
    }
}

fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum Role {
    User,
    Assistant,
    Tool,
    Error,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Msg {
    pub role: Role,
    pub text: String,
    /// Tool messages: command output, diff or input details (shown when expanded).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    /// User messages: attached file paths.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
}

impl Msg {
    pub fn new(role: Role, text: impl Into<String>) -> Msg {
        Msg { role, text: text.into(), detail: String::new(), files: vec![] }
    }
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Chat {
    pub id: u64,
    pub title: String,
    pub model: ModelSel,
    pub dir: String,
    pub session: Option<String>,
    pub msgs: Vec<Msg>,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Usage {
    pub requests: u64,
    pub input: u64,
    pub output: u64,
    pub cached: u64,
    pub cost: f64,
}

impl Usage {
    fn add(&mut self, o: &Usage) {
        self.requests += o.requests;
        self.input += o.input;
        self.output += o.output;
        self.cached += o.cached;
        self.cost += o.cost;
    }
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Limit {
    pub label: String,
    pub pct: Option<f32>,
    pub reset: Option<u64>, // unix seconds
    pub status: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Book {
    pub day: u64,
    pub today: Usage,
    pub total: Usage,
    pub limits: Vec<Limit>,
}

impl Book {
    pub fn add(&mut self, u: &Usage) {
        let d = today();
        if self.day != d {
            self.day = d;
            self.today = Usage::default();
        }
        self.today.add(u);
        self.total.add(u);
    }
    pub fn today(&self) -> Usage {
        if self.day == today() { self.today.clone() } else { Usage::default() }
    }
    pub fn set_limits(&mut self, l: Vec<Limit>) {
        for x in l {
            match self.limits.iter_mut().find(|e| e.label == x.label) {
                Some(e) => *e = x,
                None => self.limits.push(x),
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Data {
    pub dark: bool,
    pub auto: bool,
    pub last: ModelSel,
    pub dir: String,
    pub chats: Vec<Chat>,
    pub usage: [Book; 3],
    pub follow_system: bool,
    pub zoom: f32,
    pub enter_send: bool,
    pub show_tools: bool,
    pub ollama_url: String,
    pub notify: bool,
    /// Window transparency in percent: 0 = opaque, 100 = background fully see-through.
    pub transparency: u32,
    /// Ollama GPU layers per model; missing = automatic, 0 = CPU only.
    pub gpu_layers: std::collections::HashMap<String, i64>,
}

impl Default for Data {
    fn default() -> Self {
        Data {
            follow_system: false,
            notify: true,
            transparency: 0,
            gpu_layers: Default::default(),
            zoom: 1.0,
            enter_send: true,
            show_tools: true,
            ollama_url: crate::backend::OLLAMA_DEFAULT.into(),
            dark: false,
            auto: true,
            last: ModelSel::default(),
            dir: home().to_string_lossy().into(),
            chats: vec![],
            usage: Default::default(),
        }
    }
}

impl Data {
    fn path() -> PathBuf {
        PathBuf::from(std::env::var("APPDATA").unwrap_or(".".into())).join("Leaf").join("data.json")
    }
    pub fn load() -> Data {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) {
        let p = Self::path();
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        if let Ok(s) = serde_json::to_string(self) {
            let _ = std::fs::write(p, s);
        }
    }
}

pub fn home() -> PathBuf {
    PathBuf::from(std::env::var("USERPROFILE").unwrap_or(".".into()))
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn today() -> u64 {
    now() / 86400
}
