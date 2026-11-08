use cite_track_core::models::WidgetSnapshot;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AdaptiveCardSize {
    Small,
    Medium,
    Large,
}

/// Generates schema-valid Windows 11 Widgets Board Adaptive Cards v1.6 JSON.
pub fn build_win11_adaptive_card(snapshot: &WidgetSnapshot, size: AdaptiveCardSize) -> Value {
    let delta_color = if snapshot.delta_30d > 0 {
        "good"
    } else if snapshot.delta_30d < 0 {
        "attention"
    } else {
        "default"
    };

    match size {
        AdaptiveCardSize::Small => json!({
            "$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
            "type": "AdaptiveCard",
            "version": "1.6",
            "body": [
                {
                    "type": "TextBlock",
                    "text": snapshot.display_name,
                    "size": "Small",
                    "isSubtle": true,
                    "wrap": false,
                    "weight": "Bolder"
                },
                {
                    "type": "ColumnSet",
                    "spacing": "Small",
                    "columns": [
                        {
                            "type": "Column",
                            "width": "auto",
                            "items": [{
                                "type": "TextBlock",
                                "text": snapshot.formatted_total,
                                "size": "ExtraLarge",
                                "weight": "Bolder",
                                "fontType": "Monospace"
                            }]
                        },
                        {
                            "type": "Column",
                            "width": "stretch",
                            "verticalContentAlignment": "Center",
                            "items": [{
                                "type": "TextBlock",
                                "text": snapshot.formatted_delta,
                                "color": delta_color,
                                "weight": "Bolder",
                                "size": "Small"
                            }]
                        }
                    ]
                },
                {
                    "type": "TextBlock",
                    "text": format!("h-index {} · i10 {}", snapshot.h_index, snapshot.i10_index),
                    "size": "Small",
                    "isSubtle": true,
                    "spacing": "Small"
                }
            ],
            "actions": [
                {
                    "type": "Action.Execute",
                    "title": "Sync",
                    "verb": "syncNow"
                }
            ]
        }),

        AdaptiveCardSize::Medium => json!({
            "$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
            "type": "AdaptiveCard",
            "version": "1.6",
            "body": [
                {
                    "type": "ColumnSet",
                    "columns": [
                        {
                            "type": "Column",
                            "width": "stretch",
                            "items": [
                                {
                                    "type": "TextBlock",
                                    "text": snapshot.display_name,
                                    "weight": "Bolder",
                                    "size": "Medium",
                                    "wrap": false
                                },
                                {
                                    "type": "TextBlock",
                                    "text": snapshot.subtitle,
                                    "size": "Small",
                                    "isSubtle": true,
                                    "spacing": "None",
                                    "wrap": false
                                }
                            ]
                        },
                        {
                            "type": "Column",
                            "width": "auto",
                            "items": [
                                {
                                    "type": "TextBlock",
                                    "text": snapshot.formatted_delta,
                                    "color": delta_color,
                                    "weight": "Bolder",
                                    "size": "Medium"
                                }
                            ]
                        }
                    ]
                },
                {
                    "type": "ColumnSet",
                    "spacing": "Medium",
                    "columns": [
                        {
                            "type": "Column",
                            "width": "stretch",
                            "items": [
                                { "type": "TextBlock", "text": "CITATIONS", "size": "Small", "isSubtle": true },
                                { "type": "TextBlock", "text": snapshot.formatted_total, "size": "ExtraLarge", "weight": "Bolder", "spacing": "None" }
                            ]
                        },
                        {
                            "type": "Column",
                            "width": "auto",
                            "items": [
                                { "type": "TextBlock", "text": "h-INDEX", "size": "Small", "isSubtle": true },
                                { "type": "TextBlock", "text": snapshot.h_index.to_string(), "size": "Large", "weight": "Bolder", "spacing": "None" }
                            ]
                        },
                        {
                            "type": "Column",
                            "width": "auto",
                            "items": [
                                { "type": "TextBlock", "text": "i10", "size": "Small", "isSubtle": true },
                                { "type": "TextBlock", "text": snapshot.i10_index.to_string(), "size": "Large", "weight": "Bolder", "spacing": "None" }
                            ]
                        }
                    ]
                },
                {
                    "type": "Container",
                    "id": "lensImpact5y",
                    "isVisible": false,
                    "separator": true,
                    "spacing": "Small",
                    "items": [
                        {
                            "type": "FactSet",
                            "facts": [
                                { "title": "5-Year Citations", "value": snapshot.total_citations_5y.to_string() },
                                { "title": "5-Year h / i10", "value": format!("{} / {}", snapshot.h_index_5y, snapshot.i10_index_5y) },
                                { "title": format!("{} Citations", snapshot.current_year_label), "value": snapshot.current_year_citations.to_string() },
                                { "title": "Independent", "value": format!("{:.1}%", snapshot.independent_ratio_pct) },
                                { "title": "Road to h+1", "value": snapshot.h_index_road_line }
                            ]
                        }
                    ]
                },
                {
                    "type": "TextBlock",
                    "text": snapshot.notable_headline,
                    "size": "Small",
                    "isSubtle": true,
                    "spacing": "Small",
                    "wrap": true
                }
            ],
            "actions": [
                {
                    "type": "Action.ToggleVisibility",
                    "title": "Switch Metrics",
                    "targetElements": ["lensImpact5y"]
                },
                { "type": "Action.Execute", "title": "Sync Now", "verb": "syncNow" },
                { "type": "Action.Execute", "title": "Analytics Studio", "verb": "openStudio" }
            ]
        }),

        AdaptiveCardSize::Large => {
            let mut paper_items: Vec<Value> = Vec::new();
            for p in snapshot.highlighted_papers.iter().take(4) {
                let badge = if p.delta > 0 {
                    format!("{} (+{})", p.citations, p.delta)
                } else {
                    p.citations.to_string()
                };
                paper_items.push(json!({
                    "type": "ColumnSet",
                    "spacing": "Small",
                    "columns": [
                        {
                            "type": "Column",
                            "width": "stretch",
                            "items": [{
                                "type": "TextBlock",
                                "text": if p.is_starred { format!("★ {}", p.title) } else { p.title.clone() },
                                "size": "Small",
                                "wrap": false
                            }]
                        },
                        {
                            "type": "Column",
                            "width": "auto",
                            "items": [{
                                "type": "TextBlock",
                                "text": badge,
                                "size": "Small",
                                "weight": "Bolder",
                                "color": if p.delta > 0 { "good" } else { "default" }
                            }]
                        }
                    ]
                }));
            }

            json!({
                "$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
                "type": "AdaptiveCard",
                "version": "1.6",
                "body": [
                    {
                        "type": "TextBlock",
                        "text": format!("{} — {}", snapshot.display_name, snapshot.formatted_total),
                        "size": "Large",
                        "weight": "Bolder"
                    },
                    {
                        "type": "FactSet",
                        "facts": [
                            { "title": "30-Day Growth", "value": snapshot.formatted_delta },
                            { "title": "h-index / i10", "value": format!("{} / {}", snapshot.h_index, snapshot.i10_index) },
                            { "title": "Independent Ratio", "value": format!("{:.1}%", snapshot.independent_ratio_pct) },
                            { "title": "Next Milestone", "value": snapshot.h_index_road_line }
                        ]
                    },
                    {
                        "type": "Container",
                        "separator": true,
                        "spacing": "Medium",
                        "items": paper_items
                    }
                ],
                "actions": [
                    { "type": "Action.Execute", "title": "Sync Now", "verb": "syncNow" },
                    { "type": "Action.Execute", "title": "Open Analytics Studio", "verb": "openStudio" }
                ]
            })
        }
    }
}

pub fn write_adaptive_cards_bundle<P: AsRef<Path>>(
    snapshot: &WidgetSnapshot,
    base_dir: P,
) -> std::io::Result<PathBuf> {
    let out_dir = base_dir.as_ref().join("windows_widgets");
    std::fs::create_dir_all(&out_dir)?;
    for (name, size) in [
        ("small_card.json", AdaptiveCardSize::Small),
        ("medium_card.json", AdaptiveCardSize::Medium),
        ("large_card.json", AdaptiveCardSize::Large),
    ] {
        let card = build_win11_adaptive_card(snapshot, size);
        std::fs::write(out_dir.join(name), serde_json::to_vec_pretty(&card)?)?;
    }
    Ok(out_dir)
}
