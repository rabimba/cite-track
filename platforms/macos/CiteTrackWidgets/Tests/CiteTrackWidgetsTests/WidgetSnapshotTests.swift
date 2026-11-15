import Foundation
import Testing
@testable import CiteTrackWidgetKit

@Test func decodesRustWidgetSnapshotJson() throws {
    let rustJson = """
    {
      "schema_version": 1,
      "generated_at": "2026-11-06T12:00:00Z",
      "target_id": "ADA01",
      "display_name": "Dr. Ada Lovelace",
      "subtitle": "Analytical Lab",
      "menu_bar_text": "1,436 +8",
      "total_citations": 1436,
      "formatted_total": "1,436",
      "delta_7d": 3,
      "delta_30d": 8,
      "formatted_delta": "+8",
      "h_index": 19,
      "i10_index": 27,
      "independent_ratio_pct": 94.8,
      "sparkline_points": [0.1, 0.4, 0.8, 1.0],
      "sparkline_labels": ["2023", "2024", "2025", "2026"],
      "h_index_road_line": "+1 cite to reach h20",
      "rising_topic": "Agentic AI Security (+5)",
      "notable_headline": "h-index Advanced to 19!",
      "highlighted_papers": [
        {
          "id": "ADA01:P1",
          "title": "Agentic Security in Large Language Models",
          "citations": 317,
          "delta": 5,
          "is_starred": true
        }
      ]
    }
    """.data(using: .utf8)!

    let decoded = try JSONDecoder().decode(WidgetSnapshot.self, from: rustJson)
    #expect(decoded.totalCitations == 1436)
    #expect(decoded.formattedDelta == "+8")
    #expect(decoded.highlightedPapers.first?.isStarred == true)
}

@Test func decodesTodayDeltaFieldsAndToleratesLegacyPayloads() throws {
    // New payload with the v2 today-delta fields.
    let withFields = """
    {
      "schema_version": 1,
      "generated_at": "2026-11-14T12:00:00Z",
      "target_id": "ADA01",
      "display_name": "Dr. Ada Lovelace",
      "subtitle": "",
      "menu_bar_text": "1,436 \\u21912",
      "total_citations": 1436,
      "formatted_total": "1,436",
      "delta_7d": 3,
      "delta_30d": 8,
      "formatted_delta": "+8",
      "delta_today": 2,
      "delta_label": "since 2026-10-15",
      "h_index": 19,
      "i10_index": 27,
      "independent_ratio_pct": 94.8,
      "sparkline_points": [0.1, 0.4],
      "sparkline_labels": ["2025", "2026"],
      "h_index_road_line": "",
      "rising_topic": null,
      "notable_headline": "",
      "highlighted_papers": []
    }
    """.data(using: .utf8)!
    let decoded = try JSONDecoder().decode(WidgetSnapshot.self, from: withFields)
    #expect(decoded.deltaToday == 2)
    #expect(decoded.deltaLabel == "since 2026-10-15")

    // Legacy payload (pre-v2) must still decode; fields stay nil.
    let legacy = try JSONDecoder().decode(WidgetSnapshot.self, from: """
    {
      "schema_version": 1,
      "generated_at": "2026-11-06T12:00:00Z",
      "target_id": "ADA01",
      "display_name": "Dr. Ada Lovelace",
      "subtitle": "",
      "menu_bar_text": "1,436 +8",
      "total_citations": 1436,
      "formatted_total": "1,436",
      "delta_7d": 3,
      "delta_30d": 8,
      "formatted_delta": "+8",
      "h_index": 19,
      "i10_index": 27,
      "independent_ratio_pct": 94.8,
      "sparkline_points": [0.1],
      "sparkline_labels": ["2026"],
      "h_index_road_line": "",
      "rising_topic": null,
      "notable_headline": "",
      "highlighted_papers": []
    }
    """.data(using: .utf8)!)
    #expect(legacy.deltaToday == nil)
    #expect(legacy.deltaLabel == nil)
}
