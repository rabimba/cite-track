pub mod adaptive_cards;
pub mod linux;
pub mod macos;
pub mod windows;

use crate::adaptive_cards::write_adaptive_cards_bundle;
use cite_track_core::db::Database;
use cite_track_core::models::WidgetSnapshot;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostPlatform {
    Linux,
    Windows,
    MacOs,
}

pub fn detect_host_platform() -> HostPlatform {
    if cfg!(target_os = "macos") {
        HostPlatform::MacOs
    } else if cfg!(target_os = "windows") {
        HostPlatform::Windows
    } else {
        HostPlatform::Linux
    }
}

/// Broadcasts the latest `WidgetSnapshot` to all OS-native widget containers
/// (Windows 11 Adaptive Cards JSON folder, macOS WidgetKit AppGroup container,
/// and cross-platform `widget_snapshot.json`).
pub fn sync_all_os_widget_bridges(snapshot: &WidgetSnapshot) -> std::io::Result<()> {
    let data_dir = Database::default_data_dir();
    let _ = write_adaptive_cards_bundle(snapshot, &data_dir)?;
    if cfg!(target_os = "macos") {
        let _ = crate::macos::sync_macos_widgetkit_container(snapshot);
    }
    Ok(())
}

pub fn configure_launch_at_login(enable: bool, exe_path: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        return crate::linux::imp::set_linux_autostart(enable, exe_path).map_err(|e| e.to_string());
    }
    #[cfg(target_os = "windows")]
    {
        return crate::windows::imp::set_windows_launch_at_login(enable, exe_path);
    }
    #[cfg(target_os = "macos")]
    {
        return crate::macos::imp::set_macos_launch_agent(enable, exe_path)
            .map_err(|e| e.to_string());
    }
    #[allow(unreachable_code)]
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::adaptive_cards::{build_win11_adaptive_card, AdaptiveCardSize};
    use cite_track_core::models::{WidgetPaperItem, WidgetSnapshot};

    fn sample_snapshot() -> WidgetSnapshot {
        WidgetSnapshot {
            schema_version: 1,
            generated_at: "2026-11-06T12:00:00Z".to_string(),
            target_id: "ADA01".to_string(),
            display_name: "Dr. Ada Lovelace".to_string(),
            subtitle: "Analytical Lab".to_string(),
            scholar_url: "https://scholar.google.com/citations?user=ADA01".to_string(),
            menu_bar_text: "1,428 +6".to_string(),
            total_citations: 1428,
            total_citations_5y: 1210,
            formatted_total: "1,428".to_string(),
            delta_7d: 2,
            delta_30d: 6,
            formatted_delta: "+6".to_string(),
            h_index: 18,
            h_index_5y: 16,
            i10_index: 27,
            i10_index_5y: 24,
            independent_ratio_pct: 94.2,
            current_year_label: "2026".to_string(),
            current_year_citations: 340,
            yearly_counts: Vec::new(),
            sparkline_points: vec![0.1, 0.3, 0.45, 0.7, 1.0],
            sparkline_labels: vec![
                "2022".into(),
                "2023".into(),
                "2024".into(),
                "2025".into(),
                "2026".into(),
            ],
            h_index_road_line: "+1 cite on \"Agentic Security\" to reach h19".to_string(),
            rising_topic: Some("Agentic AI Security (+4)".to_string()),
            notable_headline: "Crossed 1,400 Total Citations!".to_string(),
            highlighted_papers: vec![WidgetPaperItem {
                id: "P1".to_string(),
                title: "Agentic Security in Large Language Models".to_string(),
                citations: 312,
                delta: 4,
                is_starred: true,
            }],
        }
    }

    #[test]
    fn generates_valid_win11_adaptive_cards_all_sizes() {
        let snap = sample_snapshot();
        for size in [
            AdaptiveCardSize::Small,
            AdaptiveCardSize::Medium,
            AdaptiveCardSize::Large,
        ] {
            let card = build_win11_adaptive_card(&snap, size);
            assert_eq!(card["type"], "AdaptiveCard");
            assert_eq!(card["version"], "1.6");
            assert!(card["body"].is_array());
            assert!(card["actions"].is_array());
        }
    }
}
