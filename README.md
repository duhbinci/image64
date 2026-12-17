# Image64 Tray

A tiny Windows tray app that turns screenshots into base64 text, automatically.

Coding agents that run in a terminal (Claude Code, Codex, Aider, ...) are hard to show a screenshot to, especially when
the agent runs on a remote box over SSH. You can't paste an image into an SSH session, and uploading or `scp`-ing a file
for every screenshot breaks your flow. Text, on the other hand, pastes into any terminal. So this tool watches your
clipboard, converts every screenshot you take into base64, and puts the encoded text straight on your clipboard.

Built with Rust and native Win32: no .NET runtime, no WebView, about 10–20 MB of RAM.

## Features

- Watches the clipboard for images (e.g. taken with `Win+Shift+S`).
- Saves each screenshot to history and automatically copies it in your preferred format.
- Dark clipboard window with a screenshot preview, base64 snippet cards, and one-click copy.
- Auto-copy formats:
  - **Data URI** (default): `data:image/png;base64,...`
  - **Raw base64**: the base64 payload only
  - **SSH snippet**: `base64 -d > screenshot.png <<'EOF' ... EOF`, which recreates the PNG on the remote machine. Paste it
    into the SSH session, then tell the agent to look at `screenshot.png`.
  - **SCP command to a host**: `scp "C:\Users\you\AppData\Local\Image64Tray\history\<time>.png" devbox:screenshot-<time>.png`.
    Paste it into a local PowerShell or cmd window to copy the saved PNG straight to the remote machine's home folder,
    with no base64 step. The hosts come from your `~/.ssh/config` (`%USERPROFILE%\.ssh\config`, including files it
    `Include`s); the app asks once before reading it, and only looks at `Host`, `HostName`, `User` and `Port`. Pick the
    host under **Auto-copy → SCP command to**.
  - **Off**: keep the screenshot on the clipboard, just add it to history.
- Per-card context menu to copy any format (including the SCP command for the chosen host) or delete; double-click a card or click its copy icon to copy the selected
  format.
- Tray menu: open history, pause capture, choose auto-copy format, open history folder, exit.
- Settings persist in `%LOCALAPPDATA%\Image64Tray\settings.json`.

## Build and run

Requires the [Rust toolchain](https://rustup.rs) on Windows.

```
cargo run --release
```

The standalone exe is produced at `target\release\image64-tray.exe`.

Each successful build of `master` automatically publishes a [GitHub release](../../releases) with
`Image64Tray-Setup.exe` (installer, no admin rights needed) and the portable `Image64Tray-Portable.exe`.
Releases are versioned automatically as `v1.0.<build-number>`.

## Privacy

Screenshots can contain sensitive things. Each one is stored as a PNG in `%LOCALAPPDATA%\Image64Tray\history`
(newest 50 are kept; "Clear all" deletes them). Nothing is sent anywhere by the app.

## License

Public domain (Unlicense). See [LICENSE](LICENSE).
