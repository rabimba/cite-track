# CiteTrack

**CiteTrack** is a minimal, local-first academic citation tracker, OS-native desktop widget, menu bar companion, and scholarly impact studio for **Linux**, **Windows 11**, and **macOS**.

CiteTrack pairs polite Google Scholar tracking in local SQLite with **OpenAlex** and **Semantic Scholar** enrichment for zero-CAPTCHA research topic momentum, citation intents, independent vs. self-citation metrics, and LaTeX CV / tenure packet exports.

## Highlights

- **Seamless Per-OS Native Desktop Widgets & Panel Indicators**:
  - **Linux**: Pure **GTK4 + Libadwaita + Cairo** click-to-cycle desktop widget (`cite-track-linux-widget`, `<12 MB` RAM, X11 sticky-below & Wayland `gtk4-layer-shell`), live AppIndicator / Top-Bar citation count + quick summary card, native **GNOME 45–48 Extension** (`citetrack@citetrack.org`), **KDE Plasma 6 QML Plasmoid**, and Waybar JSON (`citetrack status --format=waybar`).
  - **macOS (Sonoma 14+ / Sequoia 15+)**: Native `NSStatusItem` live inline menu bar count + anchored popover card, Dock-less background `Accessory` mode, `NSWindow` desktop wallpaper pinning, and interactive **SwiftUI `WidgetKit`** 4-lens `AppIntent` desktop widgets (`platforms/macos/CiteTrackWidgets`).
  - **Windows 11**: Live 64×64 HiDPI citation count taskbar badge (`HICON`), taskbar-anchored Fluent 2 `DesktopAcrylic` flyout card, `HWND_BOTTOM` wallpaper-pinned desktop card, and **Windows 11 Adaptive Cards v1.6** widget payloads with inline metric switching.
- **Complete Citation Tracking & Deep Scholarly Intelligence**:
  - Total citations (all-time & 5-year), **h-index**, **i10-index**, 7d/30d/90d velocity, and yearly citation histograms.
  - **Click-to-Cycle Widget Lenses**: Click the desktop widget to cycle across *Overview*, *Impact · All vs 5-Year*, *Yearly Velocity*, and *Top & Newly Cited Papers*.
  - **Road to `h + 1`** Hirsch-boundary solver, **Paper Starring**, **Time-Machine Slider**, and automatic **Annual Year Snapshots**.
  - **Multi-Profile & Lab / Co-Author Groups** with shared-paper deduplication.
  - **Topic Momentum Treemap & Velocity**, **Semantic Scholar Citation Intents** (*Methodology*, *Extends*, *Background*, *Influential*), **Net Independent Citations**, and **External Institutional Reach**.
  - **5-Theme Retina PNG/SVG Milestone Share Cards** (*Record*, *Night*, *Gazette*, *Certificate*, *Glass*), **Live LaTeX CV Macros (`citations_metrics.tex`)**, and lossless JSON Export / Merge-Import.

---

## Direct Installation (End Users)

One unified installer per OS family — it downloads the latest prebuilt release (SHA256-verified), installs, and launches:

### macOS / Linux (one line)

```bash
curl -fsSL https://raw.githubusercontent.com/rabimba/cite-track/main/install.sh | bash
```

- **macOS**: installs `CiteTrack.app` to `/Applications` (with the WidgetKit desktop-widget extension embedded), links the `citetrack` CLI into `~/.local/bin`, clears the Gatekeeper quarantine, and launches in menu bar mode.
- **Linux**: installs binaries + desktop entry + GNOME extension / KDE plasmoid into `~/.local` (no sudo needed). Debian/Ubuntu users can alternatively grab the `.deb` from the release page.

### Windows 11 (x64 & ARM64, one line in PowerShell)

```powershell
irm https://raw.githubusercontent.com/rabimba/cite-track/main/install.ps1 | iex
```

Installs to `%LOCALAPPDATA%\Programs\CiteTrack`, adds it to your user `PATH`, and creates a Start Menu shortcut. Windows users inside Git Bash/WSL can also run `install.sh` — it delegates automatically.

### Installer options (both `install.sh` and `install.ps1`)

```bash
./install.sh                      # inside a repo checkout: release if published, else build from source
./install.sh --release --version v0.1.0   # pin a release
./install.sh --from-source        # build locally (rustup + node required)
./install.sh --uninstall          # remove binaries (your SQLite data is preserved)
```

### Optional: standalone GNOME 45–48 Shell Extension

```bash
gnome-extensions install --force citetrack@citetrack.org.shell-extension.zip
```

### Uninstalling

Reinstalling always replaces the previous version cleanly — no stale files from older releases are left behind. To remove CiteTrack entirely:

- **One-line installer**: `./install.sh --uninstall` (macOS/Linux) or `.\install.ps1 -Uninstall` (Windows).
- **Linux `.deb`**: `sudo apt remove citetrack`.
- **Linux tarball**: run `./uninstall.sh` from the extracted `citetrack-<version>-linux-*` directory (honours `PREFIX` for custom prefixes).
- **macOS tarball**: run `./uninstall.sh` from the extracted `citetrack-<version>-macos` directory.
- **Windows `.exe` / `.msi`**: use **Settings → Apps → Installed apps** (or *Add/Remove Programs*).
- **Windows `.zip`**: run `uninstall.ps1` from the extracted folder.

All uninstallers preserve your local SQLite data (`~/.local/share/CiteTrack` on Linux, `~/Library/Application Support/CiteTrack` on macOS, `%LOCALAPPDATA%\CiteTrack` on Windows).

---

## Creating Redistributable Packages

### 1. Local One-Command Packaging (`dist/releases/`)

Run `make package` (or `npm run package` / `./scripts/package-release.sh`) on any OS to generate ready-to-share installers + `SHA256SUMS.txt` in `dist/releases/`:

```bash
# Build native redistributables for the current OS (.deb + .tar.gz + GNOME .zip on Linux; .dmg on macOS; .exe/.msi on Windows)
make package

# On Linux, also cross-compile the Windows x86_64 release CLI .zip via Docker
make package-all
```

### 2. Automated Multi-OS GitHub Releases (Linux + macOS Universal + Windows 11)

Pushing any `v*` tag (or clicking **Run workflow** in `.github/workflows/release.yml`) automatically builds and attaches all Linux (`.deb`, `.tar.gz`, GNOME `.zip`), macOS Universal (`.dmg`, `.tar.gz`), and Windows 11 (`-setup.exe`, `.msi`, `.zip`) installers + `SHA256SUMS.txt` to a GitHub Release:

```bash
git tag v0.1.0
git push origin v0.1.0
```

---

## Quick Build & End-to-End Verification

```bash
# 1. Build UI & full Rust workspace
npm install && npm run ui:build
cargo build --workspace

# 2. Run full 6-stage cross-OS verification suite (Rust + macOS target + GTK4/GNOME Xvfb + Tauri + Playwright + Windows Wine 10 + Live HTTPS)
make test-e2e-all

# 3. On Windows 11 (x64 or ARM64): build, test, and verify both x64 + ARM64 binaries & Playwright E2E
npm run win:verify
```
