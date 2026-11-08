import React, { useCallback, useEffect, useState } from 'react';
import { detectHostOs, fetchDashboard, fetchWidgetSnapshot } from './api';
import { AnalyticsStudio } from './surfaces/AnalyticsStudio';
import { DesktopWidgetSurface } from './surfaces/DesktopWidgetSurface';
import { QuickPopover } from './surfaces/QuickPopover';
import type { DashboardState, OsStyle, SurfaceMode, ThemeMode, WidgetSnapshot } from './types';

export const App: React.FC = () => {
  const params = new URLSearchParams(window.location.search);
  const surfaceParam = params.get('surface');
  const surface: SurfaceMode =
    surfaceParam === 'popover' || surfaceParam === 'widget' ? surfaceParam : 'studio';

  const initialTheme: ThemeMode =
    params.get('theme') === 'light'
      ? 'light'
      : params.get('theme') === 'dark'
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
  }, [osStyle, themeMode]);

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

  if (error) {
    return (
      <div className="app-root" style={{ padding: 24 }}>
        <div className="card">Backend connection error: {error}</div>
      </div>
    );
  }

  if (surface === 'widget') {
    if (!widgetSnap) return <div className="app-root" />;
    return (
      <div className="app-root" style={{ background: 'transparent' }}>
        <DesktopWidgetSurface snapshot={widgetSnap} />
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
