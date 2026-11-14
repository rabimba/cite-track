#if canImport(WidgetKit) && canImport(SwiftUI)
import AppIntents
import SwiftUI
import WidgetKit

private let activeLensKey = "CiteTrackWidgetActiveLens"

public struct CycleMetricLensIntent: AppIntent {
    public static var title: LocalizedStringResource = "Switch Citation Metric View"
    public static var description = IntentDescription("Cycles through Overview, 5-Year Impact, Yearly Velocity, and Top Papers.")

    public init() {}

    public func perform() async throws -> some IntentResult {
        let defaults = UserDefaults.standard
        let next = (defaults.integer(forKey: activeLensKey) + 1) % 4
        defaults.set(next, forKey: activeLensKey)
        WidgetCenter.shared.reloadAllTimelines()
        return .result()
    }
}

public struct RefreshCitationsIntent: AppIntent {
    public static var title: LocalizedStringResource = "Sync Citations"
    public static var description = IntentDescription("Politely refreshes your local CiteTrack snapshot.")

    public init() {}

    public func perform() async throws -> some IntentResult {
        let candidates = [
            FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".local/bin/citetrack").path,
            "/opt/homebrew/bin/citetrack",
            "/usr/local/bin/citetrack",
        ]
        if let bin = candidates.first(where: { FileManager.default.isExecutableFile(atPath: $0) }) {
            let proc = Process()
            proc.executableURL = URL(fileURLWithPath: bin)
            proc.arguments = ["sync"]
            try? proc.run()
            proc.waitUntilExit()
        }
        WidgetCenter.shared.reloadAllTimelines()
        return .result()
    }
}

public struct CiteTrackEntry: TimelineEntry {
    public let date: Date
    public let snapshot: WidgetSnapshot
    public let lens: Int
}

public struct CiteTrackTimelineProvider: TimelineProvider {
    public init() {
        Self.installSnapshotObserver()
    }

    private func currentLens() -> Int {
        let defaults = UserDefaults.standard
        return max(0, min(3, defaults.integer(forKey: activeLensKey)))
    }

    /// Observes the desktop app's snapshot-updated distributed notification so
    /// the widget reflects fresh citations promptly. Note: WidgetKit may ignore
    /// reload requests originating inside the extension; the 30-minute
    /// timeline policy below remains the guaranteed fallback.
    private static func installSnapshotObserver() {
        // Guard against duplicate observers: WidgetKit may instantiate the
        // timeline provider multiple times.
        struct Once { static var installed = false }
        if Once.installed { return }
        Once.installed = true
        DistributedNotificationCenter.default().addObserver(
            forName: Notification.Name("org.citetrack.app.snapshot-updated"),
            object: nil,
            queue: .main
        ) { _ in
            WidgetCenter.shared.reloadAllTimelines()
        }
    }

    public func placeholder(in context: Context) -> CiteTrackEntry {
        CiteTrackEntry(date: Date(), snapshot: .placeholder, lens: 0)
    }

    public func getSnapshot(in context: Context, completion: @escaping (CiteTrackEntry) -> Void) {
        let snap = context.isPreview ? .placeholder : WidgetSnapshot.loadShared()
        completion(CiteTrackEntry(date: Date(), snapshot: snap, lens: currentLens()))
    }

    public func getTimeline(in context: Context, completion: @escaping (Timeline<CiteTrackEntry>) -> Void) {
        let snap = WidgetSnapshot.loadShared()
        let entry = CiteTrackEntry(date: Date(), snapshot: snap, lens: currentLens())
        let nextRefresh = Calendar.current.date(byAdding: .minute, value: 30, to: Date()) ?? Date()
        completion(Timeline(entries: [entry], policy: .after(nextRefresh)))
    }
}

struct SmoothSparkline: Shape {
    let points: [Double]

    func path(in rect: CGRect) -> Path {
        var path = Path()
        guard points.count >= 2 else { return path }
        let stepX = rect.width / CGFloat(points.count - 1)
        let coords: [CGPoint] = points.enumerated().map { idx, val in
            let clamped = min(max(val, 0.0), 1.0)
            return CGPoint(
                x: CGFloat(idx) * stepX,
                y: rect.height - (CGFloat(clamped) * (rect.height - 4.0) + 2.0)
            )
        }
        path.move(to: coords[0])
        for i in 1..<coords.count {
            let prev = coords[i - 1]
            let curr = coords[i]
            let midX = (prev.x + curr.x) * 0.5
            path.addCurve(
                to: curr,
                control1: CGPoint(x: midX, y: prev.y),
                control2: CGPoint(x: midX, y: curr.y)
            )
        }
        return path
    }
}

struct CiteTrackWidgetEntryView: View {
    var entry: CiteTrackEntry
    @Environment(\.widgetFamily) var family

    private var lensDots: some View {
        HStack(spacing: 4) {
            ForEach(0..<4, id: \.self) { idx in
                Circle()
                    .fill(idx == entry.lens ? Color.mint : Color.secondary.opacity(0.35))
                    .frame(width: 5, height: 5)
            }
        }
    }

    var body: some View {
        let s = entry.snapshot
        VStack(alignment: .leading, spacing: 6) {
            // Interactive tap-to-cycle body using macOS 14+ AppIntents
            Button(intent: CycleMetricLensIntent()) {
                VStack(alignment: .leading, spacing: 6) {
                    if entry.lens == 0 {
                        // LENS 0: OVERVIEW
                        HStack(alignment: .center, spacing: 6) {
                            Text(s.displayName)
                                .font(.system(size: 12, weight: .semibold))
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                            Spacer()
                            lensDots
                            if s.delta30d != 0 {
                                Text(s.formattedDelta)
                                    .font(.system(size: 11, weight: .bold, design: .rounded))
                                    .monospacedDigit()
                                    .padding(.horizontal, 7)
                                    .padding(.vertical, 2)
                                    .background(Color.mint.opacity(0.18), in: Capsule())
                                    .foregroundStyle(.mint)
                                    .widgetAccentable()
                            }
                        }

                        HStack(alignment: .lastTextBaseline, spacing: 10) {
                            Text(s.formattedTotal)
                                .font(.system(size: family == .systemSmall ? 32 : 36, weight: .bold, design: .rounded))
                                .monospacedDigit()
                                .minimumScaleFactor(0.75)

                            if family != .systemSmall {
                                SmoothSparkline(points: s.sparklinePoints)
                                    .stroke(Color.mint, style: StrokeStyle(lineWidth: 1.8, lineCap: .round))
                                    .frame(height: 26)
                                    .widgetAccentable()
                            }
                        }

                        HStack(spacing: 8) {
                            Text("h-index \(s.hIndex)")
                            Text("·")
                            Text("i10 \(s.i10Index)")
                        }
                        .font(.system(size: 11.5, weight: .medium))
                        .monospacedDigit()
                        .foregroundStyle(.secondary)
                    } else if entry.lens == 1 {
                        // LENS 1: IMPACT · ALL VS 5-YEAR
                        HStack(spacing: 6) {
                            Text("Impact · All vs 5y")
                                .font(.system(size: 12, weight: .semibold))
                                .foregroundStyle(.secondary)
                            Spacer()
                            lensDots
                        }

                        HStack(alignment: .lastTextBaseline, spacing: 10) {
                            Text("h \(s.hIndex)")
                                .font(.system(size: family == .systemSmall ? 30 : 34, weight: .bold, design: .rounded))
                                .monospacedDigit()
                            Spacer()
                            VStack(alignment: .trailing, spacing: 2) {
                                Text("5y h\(s.hIndex5y ?? 0) · i10 \(s.i10Index5y ?? 0)")
                                    .font(.system(size: 11, weight: .semibold))
                                Text("5y cites: \(s.totalCitations5y ?? 0)")
                                    .font(.system(size: 10.5))
                                    .foregroundStyle(.secondary)
                            }
                            .monospacedDigit()
                        }

                        Text("🎯 \(s.hIndexRoadLine)")
                            .font(.system(size: 11, weight: .medium))
                            .foregroundStyle(.mint)
                            .lineLimit(1)
                    } else if entry.lens == 2 {
                        // LENS 2: YEARLY VELOCITY & HISTOGRAM
                        HStack(spacing: 6) {
                            Text("\(s.currentYearLabel ?? "2026") Velocity")
                                .font(.system(size: 12, weight: .semibold))
                                .foregroundStyle(.secondary)
                            Spacer()
                            lensDots
                        }

                        HStack(alignment: .bottom, spacing: 10) {
                            Text("\(s.currentYearCitations ?? 0)")
                                .font(.system(size: family == .systemSmall ? 30 : 34, weight: .bold, design: .rounded))
                                .monospacedDigit()

                            if family != .systemSmall, let yearlyCounts = s.yearlyCounts, !yearlyCounts.isEmpty {
                                let maxCount = max(1, yearlyCounts.map(\.count).max() ?? 1)
                                HStack(alignment: .bottom, spacing: 4) {
                                    ForEach(yearlyCounts.suffix(6), id: \.year) { bar in
                                        RoundedRectangle(cornerRadius: 2.5)
                                            .fill(bar.year == s.currentYearLabel ? Color.mint : Color.secondary.opacity(0.4))
                                            .frame(width: 8, height: max(4, CGFloat(bar.count) / CGFloat(maxCount) * 28))
                                    }
                                }
                            }
                        }

                        Text("7d: +\(max(0, s.delta7d)) · 30d: \(s.formattedDelta) \(s.deltaLabel ?? "30d") · Total: \(s.formattedTotal)")
                            .font(.system(size: 11))
                            .monospacedDigit()
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    } else {
                        // LENS 3: TOP & NEWLY CITED PAPERS
                        HStack(spacing: 6) {
                            Text("Top & Newly Cited")
                                .font(.system(size: 12, weight: .semibold))
                                .foregroundStyle(.secondary)
                            Spacer()
                            lensDots
                        }

                        VStack(alignment: .leading, spacing: 4) {
                            ForEach(s.highlightedPapers.prefix(family == .systemSmall ? 2 : 3)) { paper in
                                HStack {
                                    Text(paper.isStarred ? "★ \(paper.title)" : paper.title)
                                        .font(.system(size: 11))
                                        .lineLimit(1)
                                    Spacer()
                                    Text("\(paper.citations)")
                                        .font(.system(size: 11, weight: .bold))
                                        .monospacedDigit()
                                        .foregroundStyle(paper.delta > 0 ? .mint : .primary)
                                }
                            }
                        }
                    }
                }
            }
            .buttonStyle(.plain)

            if family == .systemLarge && entry.lens == 0 {
                Divider().opacity(0.35)
                ForEach(s.highlightedPapers.prefix(3)) { paper in
                    HStack {
                        Text(paper.isStarred ? "★ \(paper.title)" : paper.title)
                            .font(.system(size: 11.5))
                            .lineLimit(1)
                        Spacer()
                        Text(paper.delta > 0 ? "\(paper.citations) (+\(paper.delta))" : "\(paper.citations)")
                            .font(.system(size: 11.5, weight: .semibold))
                            .monospacedDigit()
                            .foregroundStyle(paper.delta > 0 ? .mint : .secondary)
                    }
                }
            }

            Spacer(minLength: 0)

            if family != .systemSmall {
                HStack {
                    Text(s.notableHeadline)
                        .font(.system(size: 10.5))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                    Spacer()
                    Button(intent: RefreshCitationsIntent()) {
                        Image(systemName: "arrow.clockwise")
                            .font(.system(size: 11, weight: .semibold))
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(.secondary)
                }
            }
        }
        // Native macOS Sonoma/Sequoia desktop tinting & vibrancy glass container
        .containerBackground(.fill.tertiary, for: .widget)
    }
}

public struct CiteTrackDesktopWidget: Widget {
    public let kind: String = "CiteTrackDesktopWidget"

    public init() {}

    public var body: some WidgetConfiguration {
        StaticConfiguration(kind: kind, provider: CiteTrackTimelineProvider()) { entry in
            CiteTrackWidgetEntryView(entry: entry)
        }
        .configurationDisplayName("CiteTrack")
        .description("Minimalist Google Scholar citation counter — click widget to switch metric views.")
        .supportedFamilies([.systemSmall, .systemMedium, .systemLarge])
    }
}
#endif
