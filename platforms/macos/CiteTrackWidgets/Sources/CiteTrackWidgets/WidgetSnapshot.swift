import Foundation
#if canImport(Darwin)
import Darwin
#endif

public struct WidgetPaperItem: Codable, Identifiable, Equatable, Sendable {
    public let id: String
    public let title: String
    public let citations: Int64
    public let delta: Int64
    public let isStarred: Bool

    enum CodingKeys: String, CodingKey {
        case id
        case title
        case citations
        case delta
        case isStarred = "is_starred"
    }
}

public struct WidgetYearBar: Codable, Equatable, Sendable {
    public let year: String
    public let count: Int64
}

public struct WidgetSnapshot: Codable, Equatable, Sendable {
    public let schemaVersion: UInt32
    public let generatedAt: String
    public let targetId: String
    public let displayName: String
    public let subtitle: String
    public var scholarUrl: String?
    public let menuBarText: String
    public let totalCitations: Int64
    public var totalCitations5y: Int64?
    public let formattedTotal: String
    public let delta7d: Int64
    public let delta30d: Int64
    public let formattedDelta: String
    /// Citations gained today (local day); nil on legacy pre-v2 payloads.
    public var deltaToday: Int64?
    /// `"30d"` once a true 30-day baseline exists, else `"since YYYY-MM-DD"`.
    public var deltaLabel: String?
    public let hIndex: Int64
    public var hIndex5y: Int64?
    public let i10Index: Int64
    public var i10Index5y: Int64?
    public let independentRatioPct: Double
    public var currentYearLabel: String?
    public var currentYearCitations: Int64?
    public var yearlyCounts: [WidgetYearBar]?
    public let sparklinePoints: [Double]
    public let sparklineLabels: [String]
    public let hIndexRoadLine: String
    public let risingTopic: String?
    public let notableHeadline: String
    public let highlightedPapers: [WidgetPaperItem]

    enum CodingKeys: String, CodingKey {
        case schemaVersion = "schema_version"
        case generatedAt = "generated_at"
        case targetId = "target_id"
        case displayName = "display_name"
        case subtitle
        case scholarUrl = "scholar_url"
        case menuBarText = "menu_bar_text"
        case totalCitations = "total_citations"
        case totalCitations5y = "total_citations_5y"
        case formattedTotal = "formatted_total"
        case delta7d = "delta_7d"
        case delta30d = "delta_30d"
        case formattedDelta = "formatted_delta"
        case deltaToday = "delta_today"
        case deltaLabel = "delta_label"
        case hIndex = "h_index"
        case hIndex5y = "h_index_5y"
        case i10Index = "i10_index"
        case i10Index5y = "i10_index_5y"
        case independentRatioPct = "independent_ratio_pct"
        case currentYearLabel = "current_year_label"
        case currentYearCitations = "current_year_citations"
        case yearlyCounts = "yearly_counts"
        case sparklinePoints = "sparkline_points"
        case sparklineLabels = "sparkline_labels"
        case hIndexRoadLine = "h_index_road_line"
        case risingTopic = "rising_topic"
        case notableHeadline = "notable_headline"
        case highlightedPapers = "highlighted_papers"
    }

    public static func loadShared() -> WidgetSnapshot {
        let fm = FileManager.default
        var candidateURLs: [URL] = []

        #if canImport(Darwin)
        if let pw = getpwuid(getuid()), let homePtr = pw.pointee.pw_dir {
            let realHome = URL(fileURLWithPath: String(cString: homePtr), isDirectory: true)
            candidateURLs.append(
                realHome
                    .appendingPathComponent("Library", isDirectory: true)
                    .appendingPathComponent("Application Support", isDirectory: true)
                    .appendingPathComponent("CiteTrack", isDirectory: true)
                    .appendingPathComponent("widget_snapshot.json")
            )
        }
        #endif

        if let appSupport = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask).first {
            candidateURLs.append(
                appSupport
                    .appendingPathComponent("CiteTrack", isDirectory: true)
                    .appendingPathComponent("widget_snapshot.json")
            )
        }

        for url in candidateURLs {
            if let data = try? Data(contentsOf: url),
               let decoded = try? JSONDecoder().decode(WidgetSnapshot.self, from: data) {
                return decoded
            }
        }
        return .placeholder
    }

    public static let placeholder = WidgetSnapshot(
        schemaVersion: 1,
        generatedAt: "2026-11-06T12:00:00Z",
        targetId: "preview",
        displayName: "Dr. Ada Lovelace",
        subtitle: "Analytical Computing Institute",
        menuBarText: "1,436 +8",
        totalCitations: 1436,
        formattedTotal: "1,436",
        delta7d: 3,
        delta30d: 8,
        formattedDelta: "+8",
        hIndex: 19,
        i10Index: 27,
        independentRatioPct: 94.8,
        sparklinePoints: [0.18, 0.31, 0.48, 0.64, 0.79, 1.0],
        sparklineLabels: ["2021", "2022", "2023", "2024", "2025", "2026"],
        hIndexRoadLine: "+1 cite on \"Zero-Trust Sandboxing\" to reach h20",
        risingTopic: "Agentic AI Security (+5)",
        notableHeadline: "h-index Advanced to 19!",
        highlightedPapers: [
            WidgetPaperItem(
                id: "P1",
                title: "Agentic Security in Large Language Models",
                citations: 317,
                delta: 5,
                isStarred: true
            ),
            WidgetPaperItem(
                id: "P2",
                title: "Formal Verification of Neural Compilers",
                citations: 185,
                delta: 1,
                isStarred: false
            )
        ]
    )
}
