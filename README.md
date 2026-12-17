# Image64 Tray

A tiny Windows tray app that turns screenshots into base64 text, automatically.

Coding agents that run in a terminal (Claude Code, Codex, Aider, ...) are hard to show a screenshot to, especially when
the agent runs on a remote box over SSH. You can't paste an image into an SSH session, and uploading or `scp`-ing a file
for every screenshot breaks your flow. Text, on the other hand, pastes into any terminal. So this tool watches your
clipboard, converts every screenshot you take into base64, and puts the encoded text straight on your clipboard.

Built with Rust and native Win32: no .NET runtime, no WebView, about 10–20 MB of RAM.

## Features

- Watches the clipboard for screenshots (e.g. taken with `Win+Shift+S`).
- Saves each screenshot to history and automatically copies it in your preferred format.
- Dark clipboard window with a screenshot preview, base64 snippet cards, and one-click copy.
- Auto-copy formats:
  - **Data URI** (default): `data:image/png;base64,...`
  - **Raw base64**: the base64 payload only
  - **SSH (scp to host)**: `scp "C:\Users\you\AppData\Local\Image64Tray\history\<time>.png" legion:screenshot-<time>.png`.
    Paste it into a local PowerShell or cmd window to copy the newest screenshot straight to the remote machine's home
    folder, with no base64 step, then tell the agent to look at that file. The hosts come from your `~/.ssh/config`
    (`%USERPROFILE%\.ssh\config`, including files it `Include`s); the app asks once before reading it, and only looks
    at `Host`, `HostName`, `User` and `Port`. Pick the host under **Auto-copy → SSH (scp to host)**.
  - **Auto upload**: tick **Auto upload (copies the remote path)** in the same submenu, and each new screenshot is
    sent straight to the chosen host over `ssh` (no command to paste). Turning it on asks first, and while it's on the
    tray tip and the Auto-copy button say "auto upload". Untick it to go back to copying the scp command. The remote folder defaults to
    `/tmp/image64` and is created if it's missing; change it with **Remote folder…**. When the upload finishes, the full
    remote path (e.g. `/tmp/image64/screenshot-<time>.png`) is on your clipboard, ready to paste to the agent. Uploads run
    without a prompt, so the host needs key-based sign-in (an SSH key or agent). A card's menu can also upload an older
    screenshot.
  - **Off**: keep the screenshot on the clipboard, just add it to history.
- Per-card context menu to copy any format (including the scp command for the chosen host) or delete; double-click a card or click its copy icon to copy the selected
  format.
- Tray menu: open history, pause capture, the auto-copy modes themselves (Data URI, raw, SSH with its hosts and
  auto upload, off), screenshots only, open history folder, start at login, exit. Switching modes needs no window.
- Screenshots only (on by default): images from screenshot tools (Snipping Tool / `Win+Shift+S`, Print Screen, ShareX,
  Greenshot, Lightshot, Flameshot, Snagit, PicPick, Screenpresso) are captured; an image copied from a browser or
  viewer is left alone. Untick **Screenshots only** in the tray menu to capture copied images too.
- Start at login adds an "Image64 Tray" entry under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. Turning it off in Task Manager also unticks it in the menu, and uninstalling removes it.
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
