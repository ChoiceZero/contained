<img src="assets/icon.svg" width="64" height="64" alt="">

# Contained

A lightweight launcher and update manager for portable apps, built with Rust and Tauri.

![Library](docs/screenshots/library.png)

## What it does

- **Install from releases.** Paste a GitHub repository or a manifest URL. Contained picks the file for your system, verifies its SHA-256 when the publisher provides one, and follows that source for updates.
- **Add what you already have.** Pick a folder or an AppImage, choose the executable and mark its data. Folders dropped into the library are detected.
- **Update without losing data.** Data paths and any file the release did not ship are carried over. A failed update leaves the installed version in place.
- **See what apps store.** In the app folder and outside it (`~/.config`, `~/.cache`, `AppData` and similar), with a way to open or clear each location.
- **Hide, edit, delete, theme.** Five themes with a custom accent, statistics, and a command palette on `Ctrl K`.

## How the library works

The library is one folder, `~/Contained Library` by default. Each app is a single folder inside it, with its settings in `.contained/app.json`. Copy an app folder to another library and it keeps working.

Data outside an app folder is found by matching names, so a regular install of the same app may share it. Contained never clears it unless you select it.

### Release files

`.zip`, `.tar.gz`, `.tar.xz`, `.tar`, `.AppImage` and `.exe`. When the automatic choice is wrong, pick another file or set a filter such as `App-*-x86_64.AppImage`.

GitHub allows 60 anonymous requests per hour. Set `GITHUB_TOKEN` to raise that.

### Manifest

For apps published elsewhere, over HTTPS:

```json
{
  "version": "1.2.0",
  "url": "https://example.com/app-1.2.0.zip",
  "sha256": "…",
  "notes": "Optional release notes"
}
```

## Development

Needs Rust, Node 22 and the [Tauri system packages](https://tauri.app/start/prerequisites/).

```sh
npm ci
npx tauri dev                      # run
cargo test -p contained-core       # library, storage and update engine
npm test                           # frontend helpers
npx tauri build --debug --no-bundle && node e2e/run.mjs   # real app over WebDriver (Linux)
```

- `crates/contained-core`: everything that touches files or the network, without any UI
- `src-tauri`: the Tauri commands around it
- `src`: the React interface
