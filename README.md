<img src="assets/icon.svg" width="64" height="64" alt="">

# Contained

A lightweight launcher and update manager for portable apps, built with Rust and Tauri.

![Library](docs/screenshots/library.png)

## Download

Get the latest version from the [releases page](https://github.com/ChoiceZero/contained/releases). Contained runs on 64-bit Windows and Linux.

| System | File |
|---|---|
| Windows 10 and 11 | `contained-<version>-windows-x64-setup.exe` |
| Debian, Ubuntu and relatives | `contained-<version>-linux-x64.deb` |
| Other Linux | `contained-<version>-linux-x64.AppImage` |

- **Windows** warns about the installer, because it is not signed yet. Choose "More info", then "Run anyway".
- **AppImage** files need permission to run: `chmod +x contained-*.AppImage`.

Versions that end in `-nightly.1` and so on are test builds.

## What it does

- **Install from releases.** Paste a GitHub repository or a manifest URL. Contained picks the file for your system, verifies its SHA-256 when the publisher provides one, and follows that source for updates.
- **Add what you already have.** Pick a folder or an AppImage, choose the executable and mark its data. Folders dropped into the library are detected.
- **Update without losing data.** Data paths and any file the release did not ship are carried over. A failed update leaves the installed version in place.
- **See what apps store.** In the app folder and outside it (`~/.config`, `~/.cache`, `AppData` and similar), with a way to open or clear each location.
- **Make it yours.** List or grid view, five themes with a custom accent, a command palette on `Ctrl K`, and English, Spanish, German, Portuguese and French.
- **Keep statistics, or don't.** Launch counts and activity stay on your computer. One switch hides them and stops the recording.
- **Back up and move.** Export settings, app details and history to a file, and import it elsewhere.

![Grid view](docs/screenshots/grid.png)

Contained has no accounts and sends no data to its developer. See [PRIVACY.md](PRIVACY.md) for what it stores and which servers it contacts.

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
npm test                           # frontend helpers and translations
npx tauri build --debug --no-bundle   # then, on Linux, drive the real app over WebDriver:
node e2e/library.mjs && node e2e/settings.mjs
```

- `crates/contained-core`: everything that touches files or the network, without any UI
- `src-tauri`: the Tauri commands around it
- `src`: the React interface
- `src/locales`: one file per language. Tests fail when a text or placeholder is missing.

### Releases

Start the Release or Prerelease workflow by hand under Actions. The version comes from the git tags: `0.0.1`, `0.0.2`, and `0.0.2-nightly.1` for prereleases. Both run all checks before they publish.

### Signing

Windows installers are signed once two values exist in the repository settings under Secrets and variables, Actions:

- Variable `WINDOWS_SIGN_COMMAND`: the command of your signing tool, with `%1` where the file path goes ([Tauri's guide](https://tauri.app/distribute/sign/windows/)).
- Secret `WINDOWS_SIGN_TOKEN`: the credential for that tool, which it can read from the environment variable of the same name.

The tool itself must be available on the runner, so add a step that installs it to `build-release.yml`. The workflow then checks every signature and fails if one is missing. While the variable is unset, it prints a warning and publishes unsigned installers.

When this repository is public, each file also gets a build attestation: `gh attestation verify <file> --repo ChoiceZero/contained`.

## Support

Found a problem? [Report a bug](https://github.com/ChoiceZero/contained/issues/new?template=bug.yml). For security problems, see [SECURITY.md](SECURITY.md).

Contained is free. You can support its development through [GitHub Sponsors](https://github.com/sponsors/ChoiceZero).

## License

[MIT](LICENSE), by Unax Martinez Llorente ([ChoiceZero](https://github.com/ChoiceZero)). The licenses of everything Contained is built with are listed in the app under About.
