#if canImport(WidgetKit) && canImport(SwiftUI)
import SwiftUI
import WidgetKit

@main
struct CiteTrackWidgetBundle: WidgetBundle {
    var body: some Widget {
        CiteTrackDesktopWidget()
    }
}
#endif
