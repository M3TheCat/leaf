<p align="center">
  <img src="assets/leaf.png" width="96" alt="Leaf logo">
</p>

<h1 align="center">Leaf</h1>

<p align="center">
  <b>One small Windows app for Claude Code, Codex and local Ollama models.</b><br>
  Rust + egui · no API key needed · ~11 MB single exe
</p>

<p align="center">
  <img src="docs/dark.png" width="49%" alt="Leaf in dark mode">
  <img src="docs/light.png" width="49%" alt="Leaf in light mode">
</p>

---

## Why Leaf?

Claude Code and Codex are great, but they live in the terminal. Leaf puts them, plus any local Ollama model, behind one chat window:

- 🔑 **Uses your subscription.** Claude Code and Codex run as hidden background processes with your Pro/Plus login, so you need no API key.
- 🦙 **Local models too.** Ollama is reached over its local API, or over the network if you set another address.
- ⚡ **Auto mode for every model.** Models edit files and run commands on their own. One click turns it off.
- 📊 **Usage at a glance.** Bars show your 5-hour and weekly limits, plus token counts per provider.
- 🧰 **One-click setup.** Leaf installs Claude Code, Codex and Ollama for you.

## Features

| | |
|---|---|
| 📝 **Markdown** | Headings, **bold**, *italic*, lists, quotes, tables and clickable links |
| 🎨 **Code blocks** | Syntax highlighting, a language label and a copy button |
| 📎 **Attachments** | Add files and images with drag & drop, the **+** button or **Ctrl+V**, including screenshots and files copied in Explorer |
| 🔧 **Tool steps** | Each command or file edit folds open to show its output or a red/green diff |
| 🔀 **Parallel chats** | Several chats can run at the same time. A pulsing dot marks chats that are working, a green dot marks new replies |
| ↻ **Regenerate & edit** | Re-run the last answer, or edit an earlier message and continue from there |
| 🔍 **Search** | Searches chat titles and contents from the sidebar |
| 📤 **Export** | Right-click a chat and choose *Als Markdown exportieren* |
| 🔔 **Notifications** | A Windows toast appears when a reply finishes while Leaf is in the background |
| 🌗 **Themes** | Light, dark or follow Windows, with four text sizes |

## Getting started

1. Download or build `leaf.exe` (see below) and start it.
2. Click **Leaf einrichten** to install whatever is missing, or install it yourself:
   ```powershell
   npm i -g @anthropic-ai/claude-code @openai/codex
   winget install Ollama.Ollama
   ```
3. Go to **Settings → Konten → Anmelden** and sign in once to Claude and Codex.
4. Pick a model and a working folder at the bottom, then start chatting.

## Build

You need [Rust](https://rustup.rs). The GNU toolchain also needs MinGW (`dlltool`, `windres`) on your PATH.

```powershell
cargo build --release
```

The build writes `target/release/leaf.exe`. Leaf stores its data in `%APPDATA%\Leaf\data.json`.

## How it works

```
┌──────────── Leaf (egui) ────────────┐
│  sidebar · chat view · composer     │
└──────┬──────────────┬───────────────┘
       │              │
 claude -p        codex exec        Ollama HTTP API
 stream-json      --json            /api/chat (stream)
 (hidden)         (hidden)          + optional PowerShell tool loop
```

| File | Purpose |
|---|---|
| `src/main.rs` | UI: sidebar, chat view, Markdown renderer, composer, settings |
| `src/backend.rs` | Runs the CLIs and Ollama, parses their streams, installer, notifications |
| `src/store.rs` | Saved data: chats, settings, usage |
