# Leaf

A small Windows desktop app (Rust + egui) for chatting with **Claude Code**, **Codex** and local **Ollama** models in one place.

- Claude Code and Codex run as hidden background processes and use your Pro/Plus subscription login, so no API key is needed.
- Ollama models are reached through the local API.
- Auto mode works for every model and can be switched off.
- The usage view shows 5-hour and weekly limit bars.
- Dark, light and system theme.
- Built-in installer for Claude Code, Codex and Ollama.

## Build

Requires Rust. Building with the GNU toolchain also needs MinGW (`dlltool`, `windres`) on PATH.

```powershell
cargo build --release
```

The app is written to `target/release/leaf.exe`. Data is stored in `%APPDATA%\Leaf\data.json`.
