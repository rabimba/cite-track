import GLib from 'gi://GLib';
import Gio from 'gi://Gio';
import Clutter from 'gi://Clutter';
import St from 'gi://St';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';

export default class CiteTrackExtension extends Extension {
    enable() {
        // Menu-bar-only default; user can toggle wallpaper card from the menu
        this._showDesktopWidget = false;
        this._wallpaperLens = 0;
        this._snapshot = null;
        this._signalSubId = null;
        this._fileMonitor = null;
        this._monitorDebounceId = null;

        this._buildTopBarIndicator();
        this._buildDesktopWallpaperWidget();
        this._setupSnapshotWatchers();
        this._refreshFromDiskOrDbus();
    }

    disable() {
        if (this._monitorDebounceId) {
            GLib.source_remove(this._monitorDebounceId);
            this._monitorDebounceId = null;
        }
        if (this._signalSubId) {
            Gio.DBus.session.signal_unsubscribe(this._signalSubId);
            this._signalSubId = null;
        }
        if (this._fileMonitor) {
            this._fileMonitor.cancel();
            this._fileMonitor = null;
        }
        if (this._desktopCard) {
            this._desktopCard.destroy();
            this._desktopCard = null;
        }
        if (this._indicator) {
            this._indicator.destroy();
            this._indicator = null;
        }
        this._syncBtn = null;
    }

    _resolveBin(name) {
        return GLib.find_program_in_path(name)
            || GLib.build_filenamev([GLib.get_home_dir(), '.local', 'bin', name]);
    }

    _binIsExecutable(bin) {
        try {
            return GLib.file_test(bin, GLib.FileTest.IS_EXECUTABLE);
        } catch (_e) {
            return false;
        }
    }

    _notifySpawnFailure(name) {
        try {
            const source = Gio.DBus.session;
            source.call(
                'org.freedesktop.Notifications',
                '/org/freedesktop/Notifications',
                'org.freedesktop.Notifications',
                'Notify',
                new GLib.Variant('(susssasa{sv}i)', [
                    'CiteTrack', 0, 'x-office-document-symbolic',
                    'CiteTrack CLI missing',
                    `Could not find the \u201C${name}\u201D executable. Please install it or add it to your PATH.`,
                    [], {}, -1,
                ]),
                null,
                Gio.DBusCallFlags.NONE,
                -1,
                null,
                null
            );
        } catch (_e) {
            // Notification daemon unavailable; nothing else to do
        }
    }

    // Spawn a CLI binary only after verifying it exists and is executable.
    // Returns true when the spawn was attempted, false when the binary was missing.
    _spawnCli(name, args) {
        const bin = this._resolveBin(name);
        if (!bin || !this._binIsExecutable(bin)) {
            this._notifySpawnFailure(name);
            return false;
        }
        try {
            GLib.spawn_command_line_async(`"${bin}" ${args}`);
            return true;
        } catch (_e) {
            this._notifySpawnFailure(name);
            return false;
        }
    }

    _snapshotPath() {
        const overrideDir = GLib.getenv('CITETRACK_DATA_DIR');
        const baseDir = overrideDir && overrideDir.length > 0
            ? overrideDir
            : GLib.build_filenamev([GLib.get_user_data_dir(), 'CiteTrack']);
        GLib.mkdir_with_parents(baseDir, 0o755);
        return GLib.build_filenamev([baseDir, 'widget_snapshot.json']);
    }

    _buildTopBarIndicator() {
        this._indicator = new PanelMenu.Button(0.5, this.metadata.name, false);

        const pillBox = new St.BoxLayout({
            style_class: 'citetrack-topbar-box',
            y_align: Clutter.ActorAlign.CENTER,
        });

        const icon = new St.Icon({
            icon_name: 'x-office-document-symbolic',
            style_class: 'system-status-icon citetrack-topbar-icon',
        });

        this._topBarCountLabel = new St.Label({
            text: '—',
            y_align: Clutter.ActorAlign.CENTER,
            style_class: 'citetrack-topbar-count',
        });

        this._topBarDeltaBadge = new St.Label({
            text: '',
            y_align: Clutter.ActorAlign.CENTER,
            style_class: 'citetrack-topbar-delta',
            visible: false,
        });

        pillBox.add_child(icon);
        pillBox.add_child(this._topBarCountLabel);
        pillBox.add_child(this._topBarDeltaBadge);
        this._indicator.add_child(pillBox);

        // Rich Popover Quick Card inside GNOME PopupMenu
        const cardItem = new PopupMenu.PopupBaseMenuItem({reactive: false, can_focus: false});
        const cardCol = new St.BoxLayout({vertical: true, style_class: 'citetrack-quick-card'});

        // 1. Header Row: Author + Subtitle + Sync + Studio
        const headerRow = new St.BoxLayout({
            style_class: 'citetrack-cb-header',
            y_align: Clutter.ActorAlign.CENTER,
        });
        const authorCol = new St.BoxLayout({vertical: true, x_expand: true});
        this._cbTitle = new St.Label({text: 'CiteTrack', style_class: 'citetrack-cb-title'});
        this._cbSubtitle = new St.Label({text: 'Local Citation Companion', style_class: 'citetrack-cb-subtitle'});
        authorCol.add_child(this._cbTitle);
        authorCol.add_child(this._cbSubtitle);

        this._syncBtn = new St.Button({
            label: '↻ Sync',
            style_class: 'citetrack-cb-btn',
            can_focus: true,
            y_align: Clutter.ActorAlign.CENTER,
        });
        this._syncBtn.connect('clicked', () => {
            this._syncBtn.label = 'Syncing…';
            this._triggerSync();
        });

        const studioBtn = new St.Button({
            label: 'Studio ↗',
            style_class: 'citetrack-cb-btn-primary',
            can_focus: true,
            y_align: Clutter.ActorAlign.CENTER,
        });
        studioBtn.connect('clicked', () => {
            this._indicator.menu.close();
            this._spawnCli('cite-track', '--studio');
        });

        headerRow.add_child(authorCol);
        headerRow.add_child(this._syncBtn);
        headerRow.add_child(studioBtn);
        cardCol.add_child(headerRow);

        // 2. 3-Box Metric Grid (All-Time vs 5y)
        const statGrid = new St.BoxLayout({style_class: 'citetrack-cb-grid'});
        const makeStatBox = (lblText) => {
            const box = new St.BoxLayout({vertical: true, x_expand: true, style_class: 'citetrack-cb-stat-box'});
            const lbl = new St.Label({text: lblText, style_class: 'citetrack-cb-stat-lbl'});
            const val = new St.Label({text: '0', style_class: 'citetrack-cb-stat-val'});
            const sub = new St.Label({text: '5y: 0', style_class: 'citetrack-cb-stat-sub'});
            box.add_child(lbl);
            box.add_child(val);
            box.add_child(sub);
            return {box, val, sub};
        };

        this._statCites = makeStatBox('CITATIONS');
        this._statH = makeStatBox('h-INDEX');
        this._statI10 = makeStatBox('i10-INDEX');
        statGrid.add_child(this._statCites.box);
        statGrid.add_child(this._statH.box);
        statGrid.add_child(this._statI10.box);
        cardCol.add_child(statGrid);

        // 3. 6-Year Citations Bar Chart
        this._chartWrap = new St.BoxLayout({vertical: true, style_class: 'citetrack-cb-chart-wrap', visible: false});
        const chartTitle = new St.Label({text: 'CITATIONS PER YEAR', style_class: 'citetrack-cb-stat-lbl'});
        this._barsRow = new St.BoxLayout({
            style_class: 'citetrack-cb-bars-row',
            x_expand: true,
        });
        this._chartWrap.add_child(chartTitle);
        this._chartWrap.add_child(this._barsRow);
        cardCol.add_child(this._chartWrap);

        // 4. Road to h+1 Banner
        this._roadBanner = new St.Label({
            text: '',
            style_class: 'citetrack-cb-road',
            visible: false,
        });
        cardCol.add_child(this._roadBanner);

        cardItem.add_child(cardCol);
        this._indicator.menu.addMenuItem(cardItem);

        // 5. Highlighted / Newly Cited Papers Section (clickable to open Scholar)
        this._indicator.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());
        this._papersSection = new PopupMenu.PopupMenuSection();
        this._indicator.menu.addMenuItem(this._papersSection);
        this._indicator.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());

        // 6. Compact Footer Actions
        this._indicator.menu.addAction('Open Google Scholar Profile ↗', () => {
            const url = (this._snapshot && this._snapshot.scholar_url)
                ? this._snapshot.scholar_url
                : 'https://scholar.google.com';
            Gio.AppInfo.launch_default_for_uri(url, null);
        });

        this._wallpaperToggleItem = new PopupMenu.PopupSwitchMenuItem(
            'Show GNOME Wallpaper Card (click card to cycle metrics)',
            this._showDesktopWidget
        );
        this._wallpaperToggleItem.connect('toggled', (_item, state) => {
            this._showDesktopWidget = state;
            if (this._desktopCard)
                this._desktopCard.visible = state;
        });
        this._indicator.menu.addMenuItem(this._wallpaperToggleItem);

        // Refresh from disk every time user clicks the menu bar pill
        this._indicator.menu.connect('open-state-changed', (_menu, isOpen) => {
            if (isOpen)
                this._refreshFromDiskOrDbus();
        });

        Main.panel.addToStatusArea(this.uuid, this._indicator);
    }

    _buildDesktopWallpaperWidget() {
        const monitor = Main.layoutManager.primaryMonitor;
        this._desktopCard = new St.BoxLayout({
            vertical: true,
            reactive: true,
            track_hover: true,
            visible: this._showDesktopWidget,
            style_class: 'citetrack-wallpaper-card',
        });

        const topRow = new St.BoxLayout({style_class: 'citetrack-card-toprow'});
        this._deskAuthor = new St.Label({text: 'CiteTrack', style_class: 'citetrack-card-author', x_expand: true});
        this._deskDeltaPill = new St.Label({text: '+0', style_class: 'citetrack-card-pill'});
        topRow.add_child(this._deskAuthor);
        topRow.add_child(this._deskDeltaPill);

        this._deskHeroCount = new St.Label({text: '0', style_class: 'citetrack-card-hero'});
        this._deskMetricsLine = new St.Label({text: 'h-index 0 · i10 0', style_class: 'citetrack-card-metrics'});
        this._deskFooterLine = new St.Label({text: 'Click card to switch metrics', style_class: 'citetrack-card-footer'});

        this._desktopCard.add_child(topRow);
        this._desktopCard.add_child(this._deskHeroCount);
        this._desktopCard.add_child(this._deskMetricsLine);
        this._desktopCard.add_child(this._deskFooterLine);

        // Click GNOME wallpaper card to cycle through 4 Metric Lenses
        this._desktopCard.connect('button-press-event', () => {
            this._wallpaperLens = (this._wallpaperLens + 1) % 4;
            if (this._snapshot)
                this._renderWallpaperLens(this._snapshot);
            return Clutter.EVENT_STOP;
        });

        if (monitor) {
            this._desktopCard.set_position(monitor.x + monitor.width - 344, monitor.y + 64);
        }

        const bgGroup = Main.layoutManager._backgroundGroup ?? Main.uiGroup;
        bgGroup.add_child(this._desktopCard);
    }

    _setupSnapshotWatchers() {
        this._signalSubId = Gio.DBus.session.signal_subscribe(
            'org.citetrack.Daemon',
            'org.citetrack.Daemon',
            'SummaryChanged',
            '/org/citetrack/Daemon',
            null,
            Gio.DBusSignalFlags.NONE,
            (_conn, _sender, _path, _iface, _sig, params) => {
                const [jsonStr] = params.deepUnpack();
                this._applySnapshotJson(jsonStr);
            }
        );

        const file = Gio.File.new_for_path(this._snapshotPath());
        try {
            this._fileMonitor = file.monitor_file(Gio.FileMonitorFlags.NONE, null);
            // Coalesce bursts of change events (editor write + rename + chmod)
            // into a single refresh ~150ms after the last event.
            this._fileMonitor.connect('changed', () => {
                if (this._monitorDebounceId) {
                    GLib.source_remove(this._monitorDebounceId);
                    this._monitorDebounceId = null;
                }
                this._monitorDebounceId = GLib.timeout_add(
                    GLib.PRIORITY_DEFAULT,
                    150,
                    () => {
                        this._monitorDebounceId = null;
                        this._refreshFromDiskOrDbus();
                        return GLib.SOURCE_REMOVE;
                    }
                );
            });
        } catch (_e) {
            // Ignore transient monitor errors
        }
    }

    _refreshFromDiskOrDbus() {
        const path = this._snapshotPath();
        if (GLib.file_test(path, GLib.FileTest.EXISTS)) {
            const [ok, bytes] = GLib.file_get_contents(path);
            if (ok) {
                const text = new TextDecoder('utf-8').decode(bytes);
                this._applySnapshotJson(text);
                return;
            }
        }

        Gio.DBus.session.call(
            'org.citetrack.Daemon',
            '/org/citetrack/Daemon',
            'org.citetrack.Daemon',
            'GetSnapshotJson',
            null,
            new GLib.VariantType('(s)'),
            Gio.DBusCallFlags.NONE,
            2000,
            null,
            (conn, res) => {
                try {
                    const reply = conn.call_finish(res);
                    const [jsonStr] = reply.deepUnpack();
                    this._applySnapshotJson(jsonStr);
                } catch (_err) {
                    // Daemon offline; retain last rendered state
                }
            }
        );
    }

    _triggerSync() {
        // Try the daemon's SyncNow over D-Bus first; only on failure
        // (no daemon / call error) fall back to spawning the CLI.
        Gio.DBus.session.call(
            'org.citetrack.Daemon',
            '/org/citetrack/Daemon',
            'org.citetrack.Daemon',
            'SyncNow',
            null,
            new GLib.VariantType('(b)'),
            Gio.DBusCallFlags.NONE,
            15000,
            null,
            (conn, res) => {
                let succeeded = false;
                try {
                    conn.call_finish(res);
                    succeeded = true;
                } catch (_err) {
                    succeeded = false;
                }
                if (succeeded) {
                    // Label reset only from actual completion.
                    if (this._syncBtn)
                        this._syncBtn.label = '↻ Sync';
                    this._refreshFromDiskOrDbus();
                } else {
                    // Daemon unavailable or errored: fall back to CLI spawn.
                    this._spawnCli('citetrack', 'sync');
                    if (this._syncBtn)
                        this._syncBtn.label = '↻ Sync';
                    this._refreshFromDiskOrDbus();
                }
            }
        );
    }

    _applySnapshotJson(jsonStr) {
        try {
            const snap = JSON.parse(jsonStr);
            this._snapshot = snap;

            // Top-bar pill (respects user's MenuBarFormat e.g. "413" or "413 · h11")
            this._topBarCountLabel.text = snap.menu_bar_text || snap.formatted_total || '0';
            if (snap.delta_30d > 0) {
                this._topBarDeltaBadge.text = `+${snap.delta_30d}`;
                this._topBarDeltaBadge.visible = true;
            } else {
                this._topBarDeltaBadge.visible = false;
            }

            // Popover Quick Card Header
            this._cbTitle.text = snap.display_name || 'CiteTrack';
            this._cbSubtitle.text = snap.subtitle || 'Google Scholar';

            // 3-Box Summary Grid
            const cites5y = (snap.total_citations_5y ?? snap.total_citations ?? 0).toLocaleString();
            this._statCites.val.text = snap.formatted_total || '0';
            this._statCites.sub.text = `5y: ${cites5y} (${snap.formatted_delta || '+0'})`;

            this._statH.val.text = `${snap.h_index ?? 0}`;
            this._statH.sub.text = `5y: ${snap.h_index_5y ?? snap.h_index ?? 0}`;

            const indep = typeof snap.independent_ratio_pct === 'number'
                ? snap.independent_ratio_pct.toFixed(0)
                : '100';
            this._statI10.val.text = `${snap.i10_index ?? 0}`;
            this._statI10.sub.text = `5y: ${snap.i10_index_5y ?? snap.i10_index ?? 0} · ${indep}% ind.`;

            // 6-Year Bar Chart
            const years = Array.isArray(snap.yearly_counts) ? snap.yearly_counts.slice(-6) : [];
            this._barsRow.destroy_all_children();
            if (years.length > 0) {
                const maxCount = Math.max(1, ...years.map(b => b.count || 0));
                years.forEach((b, idx) => {
                    const col = new St.BoxLayout({
                        vertical: true,
                        x_expand: true,
                        y_align: Clutter.ActorAlign.END,
                        style_class: 'citetrack-cb-bar-col',
                    });
                    const cntLbl = new St.Label({
                        text: `${b.count}`,
                        style_class: 'citetrack-cb-bar-count',
                    });
                    const barHeight = Math.max(6, Math.round(((b.count || 0) / maxCount) * 42));
                    const barFill = new St.Widget({
                        style_class: idx === years.length - 1
                            ? 'citetrack-cb-bar-fill-active'
                            : 'citetrack-cb-bar-fill',
                        height: barHeight,
                        x_expand: true,
                    });
                    const yrStr = `${b.year || ''}`;
                    const shortYr = yrStr.length === 4 ? `'${yrStr.slice(2)}` : yrStr;
                    const yrLbl = new St.Label({
                        text: shortYr,
                        style_class: 'citetrack-cb-bar-year',
                    });
                    col.add_child(cntLbl);
                    col.add_child(barFill);
                    col.add_child(yrLbl);
                    this._barsRow.add_child(col);
                });
                this._chartWrap.visible = true;
            } else {
                this._chartWrap.visible = false;
            }

            // Road to h+1 Banner
            if (snap.h_index_road_line) {
                this._roadBanner.text = `🎯 ${snap.h_index_road_line}`;
                this._roadBanner.visible = true;
            } else {
                this._roadBanner.visible = false;
            }

            // Highlighted Papers
            this._papersSection.removeAll();
            for (const p of (snap.highlighted_papers || []).slice(0, 4)) {
                const prefix = p.is_starred ? '★ ' : '';
                const suffix = p.delta > 0 ? `  [+${p.delta}]` : '';
                const item = new PopupMenu.PopupMenuItem(`${prefix}${p.title} — ${p.citations}${suffix}`);
                item.connect('activate', () => {
                    const url = snap.scholar_url || 'https://scholar.google.com';
                    Gio.AppInfo.launch_default_for_uri(url, null);
                });
                this._papersSection.addMenuItem(item);
            }

            if (this._desktopCard) {
                this._renderWallpaperLens(snap);
            }
        } catch (_e) {
            // Ignore malformed transient snapshot
        }
    }

    _renderWallpaperLens(snap) {
        const dots = [0, 1, 2, 3].map(i => (i === this._wallpaperLens ? '●' : '○')).join(' ');
        const indepPct = typeof snap.independent_ratio_pct === 'number'
            ? snap.independent_ratio_pct.toFixed(0)
            : '100';
        if (this._wallpaperLens === 0) {
            this._deskAuthor.text = `${snap.display_name || 'CiteTrack'}  ${dots}`;
            this._deskDeltaPill.text = snap.formatted_delta || '+0';
            this._deskHeroCount.text = snap.formatted_total || '0';
            this._deskMetricsLine.text = `h-index ${snap.h_index}  ·  i10 ${snap.i10_index}  ·  ${indepPct}% indep.`;
            this._deskFooterLine.text = snap.notable_headline || snap.h_index_road_line || '';
        } else if (this._wallpaperLens === 1) {
            this._deskAuthor.text = `Impact · All vs 5y  ${dots}`;
            this._deskDeltaPill.text = `i10: ${snap.i10_index}`;
            this._deskHeroCount.text = `h ${snap.h_index}`;
            this._deskMetricsLine.text = `5y h-index ${snap.h_index_5y ?? snap.h_index}  ·  5y cites ${snap.total_citations_5y ?? snap.total_citations}`;
            this._deskFooterLine.text = `🎯 ${snap.h_index_road_line || ''}`;
        } else if (this._wallpaperLens === 2) {
            const yr = snap.current_year_label || 'Year';
            this._deskAuthor.text = `${yr} Velocity  ${dots}`;
            this._deskDeltaPill.text = `${snap.formatted_delta || '+0'} 30d`;
            this._deskHeroCount.text = `${snap.current_year_citations ?? 0}`;
            const d7 = snap.delta_7d || 0;
            const d7Str = d7 >= 0 ? `+${d7}` : `${d7}`;
            this._deskMetricsLine.text = `7d: ${d7Str}  ·  30d: ${snap.formatted_delta || '+0'}  ·  Total: ${snap.formatted_total}`;
            this._deskFooterLine.text = snap.rising_topic ? `Topic: ${snap.rising_topic}` : (snap.notable_headline || '');
        } else {
            this._deskAuthor.text = `Top Papers  ${dots}`;
            this._deskDeltaPill.text = `${indepPct}% ind.`;
            const top = (snap.highlighted_papers || [])[0];
            this._deskHeroCount.text = top ? `${top.citations}` : (snap.formatted_total || '0');
            this._deskMetricsLine.text = top ? top.title : 'No papers synced yet';
            const second = (snap.highlighted_papers || [])[1];
            this._deskFooterLine.text = second ? `#2: ${second.title} (${second.citations})` : '';
        }
    }
}
