import QtQuick
import QtQuick.Layouts
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.components as PlasmaComponents
import org.kde.kirigami as Kirigami

PlasmoidItem {
    id: root
    preferredRepresentation: fullRepresentation
    Plasmoid.backgroundHints: PlasmaCore.Types.DefaultBackground | PlasmaCore.Types.ConfigurableBackground

    property string authorName: "CiteTrack"
    property string formattedTotal: "0"
    property string formattedDelta: "+0"
    property int hIndex: 0
    property int i10Index: 0
    property string notableHeadline: "Syncing local Scholar snapshot…"

    Timer {
        interval: 30000
        running: true
        repeat: true
        triggeredOnStart: true
        onTriggered: root.reloadSnapshot()
    }

    function reloadSnapshot() {
        const xhr = new XMLHttpRequest();
        const home = StandardPaths ? StandardPaths.writableLocation(StandardPaths.GenericDataLocation) : "";
        const url = home + "/CiteTrack/widget_snapshot.json";
        xhr.open("GET", url);
        xhr.onreadystatechange = function() {
            if (xhr.readyState === XMLHttpRequest.DONE && xhr.status === 200) {
                try {
                    const snap = JSON.parse(xhr.responseText);
                    root.authorName = snap.display_name || "CiteTrack";
                    root.formattedTotal = snap.formatted_total || "0";
                    root.formattedDelta = snap.formatted_delta || "+0";
                    root.hIndex = snap.h_index || 0;
                    root.i10Index = snap.i10_index || 0;
                    root.notableHeadline = snap.notable_headline || snap.h_index_road_line || "";
                } catch (e) {}
            }
        };
        xhr.send();
    }

    compactRepresentation: RowLayout {
        spacing: Kirigami.Units.smallSpacing
        PlasmaComponents.Label {
            text: root.formattedTotal
            font.bold: true
        }
        PlasmaComponents.Label {
            text: root.formattedDelta
            color: Kirigami.Theme.positiveTextColor
            visible: root.formattedDelta !== "+0"
        }
    }

    fullRepresentation: ColumnLayout {
        Layout.minimumWidth: Kirigami.Units.gridUnit * 15
        Layout.minimumHeight: Kirigami.Units.gridUnit * 8
        Layout.margins: Kirigami.Units.largeSpacing
        spacing: Kirigami.Units.smallSpacing

        RowLayout {
            Layout.fillWidth: true
            PlasmaComponents.Label {
                text: root.authorName
                opacity: 0.75
                font.weight: Font.DemiBold
                Layout.fillWidth: true
                elide: Text.ElideRight
            }
            PlasmaComponents.Label {
                text: root.formattedDelta
                color: Kirigami.Theme.positiveTextColor
                font.bold: true
            }
        }

        PlasmaComponents.Label {
            text: root.formattedTotal
            font.pointSize: Kirigami.Theme.defaultFont.pointSize * 2.6
            font.weight: Font.ExtraBold
        }

        PlasmaComponents.Label {
            text: "h-index " + root.hIndex + "  ·  i10-index " + root.i10Index
            opacity: 0.72
        }

        PlasmaComponents.Label {
            text: root.notableHeadline
            opacity: 0.85
            Layout.fillWidth: true
            elide: Text.ElideRight
            font.pointSize: Kirigami.Theme.smallFont.pointSize
        }
    }
}
