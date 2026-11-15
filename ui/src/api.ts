import type {
  AppSettings,
  DashboardState,
  OsStyle,
  Profile,
  ProfileGroup,
  ShareCardTheme,
  SyncReport,
  TimeMachineState,
  WidgetPreset,
  WidgetSnapshot,
} from './types';

declare global {
  interface Window {
    __TAURI_INTERNALS__?: {
      invoke: <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;
    };
  }
}

const isTauri = () => typeof window !== 'undefined' && Boolean(window.__TAURI_INTERNALS__?.invoke);

export function isTauriRuntime(): boolean {
  return isTauri();
}

async function tauriInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return window.__TAURI_INTERNALS__!.invoke<T>(cmd, args);
}

export async function detectHostOs(): Promise<OsStyle> {
  const params = new URLSearchParams(window.location.search);
  const override = params.get('os');
  if (override === 'macos' || override === 'windows' || override === 'linux') {
    return override;
  }
  if (isTauri()) {
    try {
      return await tauriInvoke<OsStyle>('cmd_host_platform');
    } catch {
      // fall through
    }
  }
  try {
    const r = await fetch('/api/host-platform');
    if (r.ok) {
      const data = await r.json();
      if (data.os === 'macos' || data.os === 'windows' || data.os === 'linux') {
        return data.os;
      }
    }
  } catch {
    // fall through
  }
  const ua = navigator.userAgent.toLowerCase();
  if (ua.includes('mac')) return 'macos';
  if (ua.includes('win')) return 'windows';
  return 'linux';
}

export async function fetchDashboard(profileId?: string): Promise<DashboardState> {
  if (isTauri()) {
    return tauriInvoke<DashboardState>('cmd_get_dashboard', { profileId: profileId ?? null });
  }
  const q = profileId ? `?profile_id=${encodeURIComponent(profileId)}` : '';
  const res = await fetch(`/api/dashboard${q}`);
  if (!res.ok) throw new Error(await res.text());
  return res.json();
}

export async function fetchWidgetSnapshot(): Promise<WidgetSnapshot> {
  if (isTauri()) {
    return tauriInvoke<WidgetSnapshot>('cmd_get_widget_snapshot');
  }
  const res = await fetch('/api/widget-snapshot');
  if (!res.ok) throw new Error(await res.text());
  return res.json();
}

export interface AddProfilesResult {
  profiles: Profile[];
  sync_error: string | null;
  warnings: string[];
}

export async function addProfiles(
  input: string,
  syncImmediately = true,
): Promise<AddProfilesResult> {
  if (isTauri()) {
    return tauriInvoke<AddProfilesResult>('cmd_add_profiles', { input, syncImmediately });
  }
  const res = await fetch('/api/profiles/add', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ input, sync_immediately: syncImmediately }),
  });
  if (!res.ok) throw new Error(await res.text());
  return res.json();
}

export async function deleteProfile(profileId: string): Promise<void> {
  if (isTauri()) {
    await tauriInvoke('cmd_delete_profile', { profileId });
    return;
  }
  const res = await fetch('/api/profiles/delete', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ profile_id: profileId }),
  });
  if (!res.ok) throw new Error(await res.text());
}

export async function upsertGroup(
  name: string,
  memberProfileIds: string[],
  deduplicateSharedPapers: boolean,
  id?: string,
): Promise<ProfileGroup> {
  if (isTauri()) {
    return tauriInvoke<ProfileGroup>('cmd_upsert_group', {
      id: id ?? null,
      name,
      memberProfileIds,
      deduplicateSharedPapers,
    });
  }
  const res = await fetch('/api/groups/upsert', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      id: id ?? null,
      name,
      member_profile_ids: memberProfileIds,
      deduplicate_shared_papers: deduplicateSharedPapers,
    }),
  });
  if (!res.ok) throw new Error(await res.text());
  return res.json();
}

export async function syncNow(profileId?: string): Promise<SyncReport> {
  if (isTauri()) {
    return tauriInvoke<SyncReport>('cmd_sync_now', { profileId: profileId ?? null });
  }
  const res = await fetch('/api/sync', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ profile_id: profileId ?? null }),
  });
  if (!res.ok) throw new Error(await res.text());
  return res.json();
}

export async function setPaperStarred(paperId: string, starred: boolean): Promise<void> {
  if (isTauri()) {
    await tauriInvoke('cmd_set_paper_starred', { paperId, starred });
    return;
  }
  const res = await fetch('/api/papers/star', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ paper_id: paperId, starred }),
  });
  if (!res.ok) throw new Error(await res.text());
}

export async function scrubTimeMachine(snapshotId: number): Promise<TimeMachineState | null> {
  if (isTauri()) {
    return tauriInvoke<TimeMachineState | null>('cmd_scrub_time_machine', { snapshotId });
  }
  const res = await fetch(`/api/time-machine?snapshot_id=${snapshotId}`);
  if (!res.ok) throw new Error(await res.text());
  return res.json();
}

export async function fetchShareCardSvg(profileId: string, theme: ShareCardTheme): Promise<string> {
  if (isTauri()) {
    return tauriInvoke<string>('cmd_render_share_card_svg', { profileId, theme });
  }
  const res = await fetch(
    `/api/share-card.svg?profile_id=${encodeURIComponent(profileId)}&theme=${theme}`,
  );
  if (!res.ok) throw new Error(await res.text());
  return res.text();
}

export function shareCardPngUrl(profileId: string, theme: ShareCardTheme): string {
  return `/api/share-card.png?profile_id=${encodeURIComponent(profileId)}&theme=${theme}`;
}

export async function downloadShareCardPng(
  profileId: string,
  theme: ShareCardTheme,
): Promise<void> {
  const filename = `citetrack-${profileId}-${theme}.png`;
  if (isTauri()) {
    const b64 = await tauriInvoke<string>('cmd_render_share_card_png_b64', { profileId, theme });
    const bin = atob(b64);
    const bytes = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i += 1) {
      bytes[i] = bin.charCodeAt(i);
    }
    const blob = new Blob([bytes], { type: 'image/png' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    // Revoke after the download has started; immediate revoke can cancel it.
    setTimeout(() => URL.revokeObjectURL(url), 30_000);
    return;
  }
  const a = document.createElement('a');
  a.href = shareCardPngUrl(profileId, theme);
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
}

export async function fetchAdaptiveCard(
  size: 'small' | 'medium' | 'large',
): Promise<Record<string, unknown>> {
  if (isTauri()) {
    return tauriInvoke<Record<string, unknown>>('cmd_get_adaptive_card', { size });
  }
  const res = await fetch(`/api/adaptive-card?size=${size}`);
  if (!res.ok) throw new Error(await res.text());
  return res.json();
}

export async function saveSettings(settings: AppSettings): Promise<AppSettings> {
  if (isTauri()) {
    return tauriInvoke<AppSettings>('cmd_save_settings', { settings });
  }
  const res = await fetch('/api/settings', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(settings),
  });
  if (!res.ok) throw new Error(await res.text());
  return res.json();
}

export async function fetchLatexMacros(profileId: string): Promise<string> {
  if (isTauri()) {
    return tauriInvoke<string>('cmd_export_latex', { profileId });
  }
  const res = await fetch(`/api/export-cv.tex?profile_id=${encodeURIComponent(profileId)}`);
  if (!res.ok) throw new Error(await res.text());
  return res.text();
}

export async function fetchTenureMarkdown(profileId: string): Promise<string> {
  if (isTauri()) {
    return tauriInvoke<string>('cmd_export_tenure_md', { profileId });
  }
  const res = await fetch(`/api/export-tenure.md?profile_id=${encodeURIComponent(profileId)}`);
  if (!res.ok) throw new Error(await res.text());
  return res.text();
}

export async function exportJsonBundle(): Promise<string> {
  if (isTauri()) {
    return tauriInvoke<string>('cmd_export_json');
  }
  const res = await fetch('/api/export.json');
  if (!res.ok) throw new Error(await res.text());
  return res.text();
}

export async function importJsonBundle(json: string): Promise<void> {
  if (isTauri()) {
    await tauriInvoke('cmd_import_json', { json });
    return;
  }
  const res = await fetch('/api/import.json', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ json }),
  });
  if (!res.ok) throw new Error(await res.text());
}

export async function openStudioWindow(): Promise<void> {
  if (isTauri()) {
    await tauriInvoke('cmd_open_studio');
  } else {
    window.open('/?surface=studio', '_blank');
  }
}

export async function openPopoverWindow(): Promise<void> {
  if (isTauri()) {
    await tauriInvoke('cmd_toggle_popover');
  } else {
    window.open('/?surface=popover', '_blank');
  }
}

export async function openWidgetWindow(): Promise<void> {
  if (isTauri()) {
    await tauriInvoke('cmd_toggle_widget');
  } else {
    window.open('/?surface=widget', '_blank');
  }
}

export async function hideWidgetWindow(): Promise<void> {
  if (isTauri()) {
    await tauriInvoke('cmd_hide_widget');
  }
}

export async function startWidgetDrag(): Promise<void> {
  if (isTauri()) {
    await tauriInvoke('cmd_start_widget_drag');
  }
}

export async function setWidgetPreset(preset: WidgetPreset): Promise<AppSettings | null> {
  if (isTauri()) {
    return tauriInvoke<AppSettings>('cmd_set_widget_preset', { preset });
  }
  return null;
}

export async function syncWindowTheme(dark: boolean): Promise<void> {
  if (isTauri()) {
    try {
      await tauriInvoke('cmd_sync_window_theme', { dark });
    } catch {
      // Best-effort native DWM theme synchronization
    }
  }
}

export async function openExternalUrl(url: string): Promise<void> {
  if (!url) return;
  if (isTauri()) {
    await tauriInvoke('cmd_open_external_url', { url });
  } else {
    window.open(url, '_blank', 'noopener,noreferrer');
  }
}
