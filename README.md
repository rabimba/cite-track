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

### Linux (Ubuntu / Debian `.deb`, Portable `.tar.gz`, or GNOME Extension)

```bash
# Option A: Debian / Ubuntu / Pop!_OS / Mint (.deb installer)
sudo apt install ./citetrack_0.1.0_amd64.deb

# Option B: Any Linux distro without sudo (Fedora, Arch, openSUSE, Ubuntu)
tar -xzf citetrack-0.1.0-linux-x86_64.tar.gz
./citetrack-0.1.0-linux-x86_64/install.sh

# Option C: One-line installer from GitHub Releases
curl -fsSL https://raw.githubusercontent.com/rabimba/cite-track/main/scripts/get-citetrack.sh | bash

# Optional: Install standalone GNOME 45–48 Shell Extension
gnome-extensions install --force citetrack@citetrack.org.shell-extension.zip
```

### macOS (Sonoma 14+ / Sequoia 15+)

1. Open **`CiteTrack_0.1.0_macos.dmg`** and drag **CiteTrack.app** into `/Applications` (or run the one-line installer above to install both `CiteTrack.app` and `~/.local/bin/citetrack`).

### Windows 11 (x64 & ARM64)

1. **Intel / AMD (x64)**: Run **`CiteTrack_0.1.0_windows_x64-setup.exe`** (NSIS wizard) or **`CiteTrack_0.1.0_windows_x64.msi`** (MSI installer), or extract `citetrack-0.1.0-windows-x86_64.zip`.
2. **Snapdragon / Windows on ARM (ARM64)**: Run **`CiteTrack_0.1.0_windows_arm64-setup.exe`** (native `aarch64-pc-windows-msvc` NSIS wizard), or extract `citetrack-0.1.0-windows-arm64.zip`.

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
