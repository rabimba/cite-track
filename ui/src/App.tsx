import React, { useCallback, useEffect, useState } from 'react';
import {
  detectHostOs,
  fetchDashboard,
  fetchWidgetSnapshot,
  isTauriRuntime,
  syncWindowTheme,
} from './api';
import { AnalyticsStudio } from './surfaces/AnalyticsStudio';
import { DesktopWidgetSurface } from './surfaces/DesktopWidgetSurface';
import { QuickPopover } from './surfaces/QuickPopover';
import type { DashboardState, OsStyle, SurfaceMode, ThemeMode, WidgetSnapshot } from './types';

export const App: React.FC = () => {
  const params = new URLSearchParams(window.location.search);
  const surfaceParam = params.get('surface');
  const surface: SurfaceMode =
    surfaceParam === 'popover' || surfaceParam === 'widget' ? surfaceParam : 'studio';
  const desktopRuntime = isTauriRuntime();
  const explicitThemeParam = params.get('theme');

  const initialTheme: ThemeMode =
    explicitThemeParam === 'light'
      ? 'light'
      : explicitThemeParam === 'dark'
        ? 'dark'
        : window.matchMedia?.('(prefers-color-scheme: dark)').matches
          ? 'dark'
          : 'light';

  const [osStyle, setOsStyle] = useState<OsStyle>('linux');
  const [themeMode, setThemeMode] = useState<ThemeMode>(initialTheme);
  const [dashboard, setDashboard] = useState<DashboardState | null>(null);
  const [widgetSnap, setWidgetSnap] = useState<WidgetSnapshot | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    detectHostOs().then(setOsStyle);
  }, []);

  useEffect(() => {
    document.documentElement.setAttribute('data-os', osStyle);
    document.documentElement.setAttribute('data-theme', themeMode);
    document.documentElement.setAttribute('data-surface', surface);
    document.documentElement.setAttribute('data-tauri', desktopRuntime ? 'true' : 'false');
    if (surface === 'studio' && desktopRuntime) {
      void syncWindowTheme(themeMode === 'dark');
    }
  }, [osStyle, themeMode, surface, desktopRuntime]);

  useEffect(() => {
    if (explicitThemeParam === 'light' || explicitThemeParam === 'dark') return;
    const mq = window.matchMedia?.('(prefers-color-scheme: dark)');
    if (!mq?.addEventListener) return;
    const onSystemTheme = (ev: MediaQueryListEvent) => {
      setThemeMode(ev.matches ? 'dark' : 'light');
    };
    mq.addEventListener('change', onSystemTheme);
    return () => mq.removeEventListener('change', onSystemTheme);
  }, [explicitThemeParam]);

  const reload = useCallback(
    async (profileId?: string) => {
      try {
        if (surface === 'widget') {
          const ws = await fetchWidgetSnapshot();
          setWidgetSnap(ws);
        } else {
          const dash = await fetchDashboard(profileId);
          setDashboard(dash);
        }
        setError(null);
      } catch (err) {
        setError(err instanceof Error ? err.message : String(err));
      }
    },
    [surface],
  );

  useEffect(() => {
    reload();
  }, [reload]);

  // Listen for instant cross-window refresh & theme events from Tauri backend
  useEffect(() => {
    const onRefreshEvent = () => {
      void reload();
    };
    const onThemeEvent = (ev: Event) => {
      const detail = (ev as CustomEvent<string>).detail;
      if (detail === 'dark' || detail === 'light') {
        setThemeMode(detail);
      }
    };
    window.addEventListener('citetrack:refresh', onRefreshEvent);
    window.addEventListener('citetrack:theme', onThemeEvent);
    return () => {
      window.removeEventListener('citetrack:refresh', onRefreshEvent);
      window.removeEventListener('citetrack:theme', onThemeEvent);
    };
  }, [reload]);

  // Desktop widget: poll for snapshot updates so it stays fresh while open.
  useEffect(() => {
    if (surface !== 'widget') return;
    const interval = window.setInterval(() => {
      reload();
    }, 15_000);
    return () => window.clearInterval(interval);
  }, [surface, reload]);

  if (error) {
    return (
      <div className="app-root" style={{ padding: surface === 'widget' ? 10 : 24 }}>
        <div className="card" style={{ fontSize: 12 }}>
          Backend connection error: {error}
          <div style={{ marginTop: 10 }}>
            <button
              className="btn btn-primary"
              type="button"
              onClick={() => reload()}
              data-testid="retry-connection-btn"
            >
              ↻ Retry
            </button>
          </div>
        </div>
      </div>
    );
  }

  if (surface === 'widget') {
    if (!widgetSnap) return <div className="app-root" style={{ background: 'transparent' }} />;
    return (
      <div className="app-root" style={{ background: 'transparent' }}>
        <DesktopWidgetSurface
          snapshot={widgetSnap}
          initialPreset={widgetSnap.widget_preset ?? dashboard?.settings.widget_preset}
          isDesktopWindow={desktopRuntime}
          onRefresh={() => reload()}
        />
      </div>
    );
  }

  if (!dashboard) {
    return <div className="app-root" />;
  }

  if (surface === 'popover') {
    return (
      <div className="app-root">
        <QuickPopover dashboard={dashboard} onRefresh={reload} />
      </div>
    );
  }

  return (
    <div className="app-root">
      <AnalyticsStudio
        dashboard={dashboard}
        osStyle={osStyle}
        setOsStyle={setOsStyle}
        themeMode={themeMode}
        setThemeMode={setThemeMode}
        onRefresh={reload}
      />
    </div>
  );
};
