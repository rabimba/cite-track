# CiteTrack

**CiteTrack** is a minimal, local-first academic citation tracker, OS-native desktop widget, menu bar companion, and scholarly impact studio for **Linux**, **Windows 11**, and **macOS**.

Inspired by [CiteBar](https://github.com/hichipli/CiteBar), CiteTrack brings 100% CiteBar parity to every desktop OS while pairing polite Google Scholar tracking with **OpenAlex** and **Semantic Scholar** enrichment for zero-CAPTCHA research topic momentum, citation intents, independent vs. self-citation metrics, and LaTeX CV / tenure packet exports.

## Highlights

- **Seamless Per-OS Native Desktop Widgets & Panel Indicators**:
  - **Linux**: Pure **GTK4 + Libadwaita + Cairo** vector desktop widget (`cite-track-linux-widget`, `<12 MB` RAM, X11 sticky-below & Wayland `gtk4-layer-shell`), native **GNOME 45–48 Extension** (`citetrack@citetrack.org` providing both an inline Top-Bar count pill and a seamless `_backgroundGroup` wallpaper widget), **KDE Plasma 6 QML Plasmoid**, and Waybar JSON (`citetrack status --format=waybar`).
  - **macOS (Sonoma 14+ / Sequoia 15+)**: Native `NSStatusItem` live inline menu bar count (`1,436 +8`) + declarative **SwiftUI `WidgetKit`** desktop widget (`platforms/macos/CiteTrackWidgets`) with automatic Sonoma/Sequoia `vibrant` wallpaper glass tinting.
  - **Windows 11**: Native System Tray + Fluent 2 `DesktopAcrylic` (`DWMSBT_TRANSIENTWINDOW`, `HWND_BOTTOM`) desktop-pinned card + **Windows 11 Adaptive Cards v1.6** widget payloads.
- **Full CiteBar Parity + Deep Citation Intelligence**:
  - Total citations, **h-index**, **i10-index**, 7d/30d/90d velocity, and yearly citation histograms.
  - **Road to `h + 1`** Hirsch-boundary solver, **Paper Starring**, **Time-Machine Slider**, and automatic **New Year Snapshots**.
  - **Multi-Profile & Lab / Co-Author Groups** with shared-paper deduplication.
  - **Topic Momentum Treemap & Velocity**, **Semantic Scholar Citation Intents** (*Methodology*, *Extends*, *Background*, *Influential*), **Net Independent Citations**, and **External Institutional Reach**.
  - **5-Theme Retina PNG/SVG Milestone Share Cards** (*Record*, *Night*, *Gazette*, *Certificate*, *Glass*), **Live LaTeX CV Macros (`citations_metrics.tex`)**, and lossless JSON Export / Merge-Import.

## Quick Build & End-to-End Verification

```bash
# 1. Build UI & full Rust workspace
npm install && npm run ui:build
cargo build --workspace

# 2. Run Rust Core, OS & Adaptive Card unit/integration tests
cargo test --workspace

# 3. Run Native Linux GTK4/Cairo Widget, D-Bus & GNOME 46 E2E (Xvfb)
./scripts/test-e2e-linux.sh

# 4. Run Cross-Compiled Windows .exe Build & Wine64 E2E (Docker + cargo-xwin)
./scripts/test-windows-cross.sh

# 5. Run Playwright Multi-OS Native Design & Interactive E2E
npx playwright test
```
