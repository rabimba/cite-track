use crate::analytics::{format_int_thousands, truncate_str};
use crate::error::{CiteTrackError, Result};
use crate::models::{CitationAnalytics, Profile, ShareCardTheme, Snapshot};
use resvg::{tiny_skia, usvg};

struct Palette {
    bg_start: &'static str,
    bg_end: &'static str,
    card_fill: &'static str,
    border: &'static str,
    fg_primary: &'static str,
    fg_muted: &'static str,
    accent: &'static str,
    badge_bg: &'static str,
    badge_fg: &'static str,
    bar_fill: &'static str,
    font_family: &'static str,
    eyebrow: &'static str,
}

fn palette_for(theme: ShareCardTheme) -> Palette {
    match theme {
        ShareCardTheme::Record => Palette {
            bg_start: "#FAFAFA",
            bg_end: "#F0F2F5",
            card_fill: "#FFFFFF",
            border: "#E2E6EC",
            fg_primary: "#0F172A",
            fg_muted: "#64748B",
            accent: "#0D9488",
            badge_bg: "#E6F7F5",
            badge_fg: "#0F766E",
            bar_fill: "#0D9488",
            font_family: "SF Pro Display, Segoe UI, Ubuntu, Noto Sans, Nimbus Sans, sans-serif",
            eyebrow: "CITATION RECORD",
        },
        ShareCardTheme::Night => Palette {
            bg_start: "#090D16",
            bg_end: "#111827",
            card_fill: "#131C2E",
            border: "#24324B",
            fg_primary: "#F8FAFC",
            fg_muted: "#94A3B8",
            accent: "#34D399",
            badge_bg: "#0F2F2A",
            badge_fg: "#34D399",
            bar_fill: "#38BDF8",
            font_family: "SF Pro Display, Segoe UI, Ubuntu, Noto Sans, Nimbus Sans, sans-serif",
            eyebrow: "ACADEMIC IMPACT · NIGHT EDITION",
        },
        ShareCardTheme::Gazette => Palette {
            bg_start: "#F7F3EA",
            bg_end: "#EFE8D8",
            card_fill: "#FCF9F2",
            border: "#D6CCB8",
            fg_primary: "#1C1917",
            fg_muted: "#57534E",
            accent: "#B45309",
            badge_bg: "#FEF3C7",
            badge_fg: "#92400E",
            bar_fill: "#78350F",
            font_family: "Georgia, Nimbus Roman, Times New Roman, serif",
            eyebrow: "SCHOLARLY GAZETTE DISPATCH",
        },
        ShareCardTheme::Certificate => Palette {
            bg_start: "#F8FAFC",
            bg_end: "#EEF2FF",
            card_fill: "#FFFFFF",
            border: "#C7D2FE",
            fg_primary: "#1E1B4B",
            fg_muted: "#4F46E5",
            accent: "#4338CA",
            badge_bg: "#EEF2FF",
            badge_fg: "#3730A3",
            bar_fill: "#4F46E5",
            font_family: "SF Pro Display, Segoe UI, Ubuntu, Noto Sans, Nimbus Sans, sans-serif",
            eyebrow: "VERIFIED CITATION MILESTONE",
        },
        ShareCardTheme::Glass => Palette {
            bg_start: "#0F172A",
            bg_end: "#1E293B",
            card_fill: "#1E293B",
            border: "#334155",
            fg_primary: "#F1F5F9",
            fg_muted: "#94A3B8",
            accent: "#2DD4BF",
            badge_bg: "#133337",
            badge_fg: "#5EEAD4",
            bar_fill: "#2DD4BF",
            font_family: "SF Pro Display, Segoe UI, Ubuntu, Noto Sans, Nimbus Sans, sans-serif",
            eyebrow: "CITETRACK · LIVE SNAPSHOT",
        },
    }
}

pub fn generate_share_card_svg(
    theme: ShareCardTheme,
    profile: &Profile,
    snapshot: &Snapshot,
    analytics: &CitationAnalytics,
    delta_label: &str,
) -> String {
    let p = palette_for(theme);
    let author = xml_escape(&truncate_str(&profile.display_name, 36));
    let affiliation = xml_escape(&truncate_str(
        if profile.affiliation.is_empty() {
            "Academic Scholar Profile"
        } else {
            &profile.affiliation
        },
        56,
    ));
    let total_str = format_int_thousands(snapshot.total_citations);
    let delta_sign = if analytics.delta_30d >= 0 { "+" } else { "" };
    let delta_str = format!(
        "{delta_sign}{} ({delta_label})",
        format_int_thousands(analytics.delta_30d)
    );
    let indep_str = format!("{:.1}%", analytics.independent_ratio_pct);
    let top_topic = analytics
        .topic_momentum
        .first()
        .map(|t| xml_escape(&truncate_str(&t.topic, 34)))
        .unwrap_or_else(|| "Research Portfolio".to_string());
    let captured = xml_escape(&snapshot.captured_date);

    // Build last 8 years histogram bars
    let years_vec: Vec<(&String, &i64)> = snapshot.yearly_counts.iter().rev().take(8).collect();
    let years_ordered: Vec<(&String, &i64)> = years_vec.into_iter().rev().collect();
    let max_bar = years_ordered
        .iter()
        .map(|(_, v)| **v)
        .max()
        .unwrap_or(1)
        .max(1);

    let mut bars_svg = String::new();
    let chart_x = 640.0f64;
    let chart_y_bottom = 520.0f64;
    let max_bar_h = 185.0f64;
    let bar_w = 40.0f64;
    let gap = 16.0f64;

    for (idx, (yr, val)) in years_ordered.iter().enumerate() {
        let h = ((**val as f64 / max_bar as f64) * max_bar_h).max(6.0);
        let x = chart_x + (idx as f64) * (bar_w + gap);
        let y = chart_y_bottom - h;
        let yr_short = if yr.len() == 4 { &yr[2..] } else { yr.as_str() };
        bars_svg.push_str(&format!(
            r#"<rect x="{x:.1}" y="{y:.1}" width="{bar_w:.1}" height="{h:.1}" rx="6" fill="{bar_fill}" opacity="0.88"/>
               <text x="{tx:.1}" y="{ty:.1}" font-family="{ff}" font-size="15" fill="{muted}" text-anchor="middle">'{yr_s}</text>"#,
            tx = x + bar_w / 2.0,
            ty = chart_y_bottom + 26.0,
            bar_fill = p.bar_fill,
            ff = p.font_family,
            muted = p.fg_muted,
            yr_s = xml_escape(yr_short),
        ));
    }

    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="675" viewBox="0 0 1200 675">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0%" stop-color="{bg_start}"/>
      <stop offset="100%" stop-color="{bg_end}"/>
    </linearGradient>
  </defs>
  <rect width="1200" height="675" fill="url(#bg)"/>
  <rect x="48" y="44" width="1104" height="587" rx="28" fill="{card_fill}" stroke="{border}" stroke-width="2"/>

  <text x="104" y="112" font-family="{ff}" font-size="16" font-weight="700" letter-spacing="2" fill="{accent}">{eyebrow}</text>
  <text x="1096" y="112" font-family="{ff}" font-size="16" fill="{muted}" text-anchor="end">{captured}</text>

  <text x="104" y="168" font-family="{ff}" font-size="38" font-weight="700" fill="{fg}">{author}</text>
  <text x="104" y="204" font-family="{ff}" font-size="20" fill="{muted}">{affiliation}</text>

  <text x="104" y="274" font-family="{ff}" font-size="17" font-weight="600" fill="{muted}">TOTAL CITATIONS</text>
  <text x="104" y="376" font-family="{ff}" font-size="92" font-weight="800" fill="{fg}">{total_str}</text>

  <rect x="104" y="402" width="196" height="40" rx="20" fill="{badge_bg}"/>
  <text x="202" y="428" font-family="{ff}" font-size="18" font-weight="700" fill="{badge_fg}" text-anchor="middle">{delta_str}</text>

  <line x1="104" y1="478" x2="576" y2="478" stroke="{border}" stroke-width="1.5"/>

  <text x="104" y="516" font-family="{ff}" font-size="15" font-weight="600" fill="{muted}">h-INDEX</text>
  <text x="104" y="556" font-family="{ff}" font-size="36" font-weight="700" fill="{fg}">{h_idx}</text>

  <text x="254" y="516" font-family="{ff}" font-size="15" font-weight="600" fill="{muted}">i10-INDEX</text>
  <text x="254" y="556" font-family="{ff}" font-size="36" font-weight="700" fill="{fg}">{i10_idx}</text>

  <text x="414" y="516" font-family="{ff}" font-size="15" font-weight="600" fill="{muted}">INDEPENDENT</text>
  <text x="414" y="556" font-family="{ff}" font-size="36" font-weight="700" fill="{fg}">{indep_str}</text>

  <text x="640" y="294" font-family="{ff}" font-size="16" font-weight="600" fill="{muted}">CITATIONS PER YEAR</text>
  {bars_svg}

  <text x="104" y="602" font-family="{ff}" font-size="16" fill="{muted}">Top Momentum Topic: <tspan fill="{fg}" font-weight="600">{top_topic}</tspan></text>
  <text x="1096" y="602" font-family="{ff}" font-size="15" font-weight="600" fill="{muted}" text-anchor="end">CiteTrack</text>
</svg>"##,
        bg_start = p.bg_start,
        bg_end = p.bg_end,
        card_fill = p.card_fill,
        border = p.border,
        ff = p.font_family,
        accent = p.accent,
        eyebrow = p.eyebrow,
        captured = captured,
        fg = p.fg_primary,
        muted = p.fg_muted,
        author = author,
        affiliation = affiliation,
        total_str = total_str,
        badge_bg = p.badge_bg,
        badge_fg = p.badge_fg,
        delta_str = xml_escape(&delta_str),
        h_idx = snapshot.h_index,
        i10_idx = snapshot.i10_index,
        indep_str = indep_str,
        bars_svg = bars_svg,
        top_topic = top_topic,
    )
}

fn shared_fontdb() -> std::sync::Arc<usvg::fontdb::Database> {
    static FONT_DB: std::sync::OnceLock<std::sync::Arc<usvg::fontdb::Database>> =
        std::sync::OnceLock::new();
    std::sync::Arc::clone(FONT_DB.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        std::sync::Arc::new(db)
    }))
}

pub fn compact_tray_count(total_citations: i64) -> String {
    let n = total_citations.max(0);
    if n < 10_000 {
        n.to_string()
    } else if n < 100_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else if n < 1_000_000 {
        format!("{}k", n / 1_000)
    } else {
        format!("{:.1}m", n as f64 / 1_000_000.0)
    }
}

/// Renders a crisp 64×64 straight-RGBA taskbar notification badge for platforms
/// where native system tray icons do not display text labels (such as Windows 11 `Shell_NotifyIconW`).
pub fn render_tray_badge_rgba(total_citations: i64, delta_30d: i64) -> Result<(Vec<u8>, u32, u32)> {
    let label = compact_tray_count(total_citations);
    let font_size = match label.len() {
        0..=2 => 31,
        3 => 25,
        4 => 19,
        _ => 15,
    };
    let text_y = match label.len() {
        0..=2 => 42,
        3 => 40,
        _ => 38,
    };
    let delta_dot = if delta_30d > 0 {
        r##"<circle cx="52" cy="12" r="5.5" fill="#34D399" stroke="#0B1324" stroke-width="2"/>"##
    } else {
        ""
    };

    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64">
  <rect x="2" y="2" width="60" height="60" rx="14" fill="#0F172A" stroke="#334155" stroke-width="2"/>
  <rect x="12" y="51" width="40" height="4.5" rx="2.25" fill="#10B981"/>
  {delta_dot}
  <text x="32" y="{text_y}" text-anchor="middle" fill="#F8FAFC" font-family="Segoe UI, SF Pro Display, Ubuntu, Noto Sans, Arial, sans-serif" font-size="{font_size}" font-weight="800">{label}</text>
</svg>"##,
        delta_dot = delta_dot,
        text_y = text_y,
        font_size = font_size,
        label = xml_escape(&label),
    );

    let opt = usvg::Options {
        fontdb: shared_fontdb(),
        ..usvg::Options::default()
    };

    let tree = usvg::Tree::from_str(&svg, &opt)
        .map_err(|e| CiteTrackError::Render(format!("Tray badge SVG parse error: {e}")))?;

    let width = 64u32;
    let height = 64u32;
    let mut pixmap = tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| CiteTrackError::Render("Failed to allocate tray pixmap".to_string()))?;

    resvg::render(&tree, tiny_skia::Transform::default(), &mut pixmap.as_mut());

    // Convert premultiplied RGBA from tiny-skia to straight RGBA8888 expected by Tauri / Win32 HICON
    let mut rgba = pixmap.take();
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            px[0] = ((px[0] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[1] = ((px[1] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[2] = ((px[2] as u32 * 255 + a / 2) / a).min(255) as u8;
        }
    }

    Ok((rgba, width, height))
}

pub fn render_share_card_png(
    theme: ShareCardTheme,
    profile: &Profile,
    snapshot: &Snapshot,
    analytics: &CitationAnalytics,
    delta_label: &str,
) -> Result<Vec<u8>> {
    let svg = generate_share_card_svg(theme, profile, snapshot, analytics, delta_label);
    let opt = usvg::Options {
        fontdb: shared_fontdb(),
        ..usvg::Options::default()
    };

    let tree = usvg::Tree::from_str(&svg, &opt)
        .map_err(|e| CiteTrackError::Render(format!("SVG parse error: {e}")))?;

    let size = tree.size().to_int_size();
    let mut pixmap = tiny_skia::Pixmap::new(size.width(), size.height())
        .ok_or_else(|| CiteTrackError::Render("Failed to allocate pixmap".to_string()))?;

    resvg::render(&tree, tiny_skia::Transform::default(), &mut pixmap.as_mut());
    pixmap
        .encode_png()
        .map_err(|e| CiteTrackError::Render(format!("PNG encode error: {e}")))
}

fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compact_tray_count_and_win11_badge_rgba() {
        assert_eq!(compact_tray_count(413), "413");
        assert_eq!(compact_tray_count(9999), "9999");
        assert_eq!(compact_tray_count(14_280), "14.3k");
        assert_eq!(compact_tray_count(142_800), "142k");

        let (rgba, w, h) = render_tray_badge_rgba(413, 8).expect("tray badge render");
        assert_eq!(w, 64);
        assert_eq!(h, 64);
        assert_eq!(rgba.len(), 64 * 64 * 4);
        // Verify non-transparent pixels exist inside the badge
        assert!(rgba.chunks_exact(4).any(|px| px[3] == 255));
    }
}
