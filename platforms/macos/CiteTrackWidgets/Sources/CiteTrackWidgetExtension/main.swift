#if canImport(WidgetKit) && canImport(SwiftUI)
import SwiftUI
import WidgetKit
import CiteTrackWidgetKit

@main
struct CiteTrackWidgetBundle: WidgetBundle {
    var body: some Widget {
        CiteTrackDesktopWidget()
    }
}
#endif
