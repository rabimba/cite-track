import React, { useRef, useState } from 'react';
import { openExternalUrl, openStudioWindow, saveSettings, scrubTimeMachine, setPaperStarred, syncNow } from '../api';
import { YearlyHistogramSvg } from '../components/Charts';
import type { DashboardState, TimeMachineState } from '../types';

export const QuickPopover: React.FC<{
  dashboard: DashboardState;
  onRefresh: (profileId?: string) => Promise<void>;
}> = ({ dashboard, onRefresh }) => {
  const [syncing, setSyncing] = useState(false);
  const [tmIndex, setTmIndex] = useState<number | null>(null);
  const [tmState, setTmState] = useState<TimeMachineState | null>(null);
  // Monotonic request-id guard: only the latest scrub request may set tm state.
  const tmReqId = useRef(0);
  const [actionError, setActionError] = useState<string | null>(null);

  const snap = tmState?.snapshot ?? dashboard.latest_snapshot;
  const points = dashboard.time_machine_points;
  const sliderVal = tmIndex ?? Math.max(0, points.length - 1);

  const handleSlider = (idx: number) => {
    setTmIndex(idx);
    if (idx >= points.length - 1) {
      setTmState(null);
      return;
    }
    const pt = points[idx];
    if (pt) {
      // Ignore out-of-order scrub responses (slider drag races).
      const reqId = ++tmReqId.current;
      scrubTimeMachine(pt.snapshot_id)
        .then((state) => {
          if (reqId === tmReqId.current) setTmState(state);
        })
        .catch(() => {
          if (reqId === tmReqId.current) setTmState(null);
        });
    }
  };

  const handleSync = async () => {
    setSyncing(true);
    try {
      const rep = await syncNow(dashboard.active_profile?.id);
      setTmIndex(null);
      setTmState(null);
      await onRefresh(dashboard.active_profile?.id);
      setActionError(
        rep.warnings.length > 0 ? rep.warnings.join(' · ') : null,
      );
    } catch (err) {
      setActionError(`Sync failed: ${err instanceof Error ? err.message : String(err)}`);
    } finally {
      setSyncing(false);
    }
  };

  const handleToggleStar = async (paperId: string, nextStarred: boolean) => {
    try {
      await setPaperStarred(paperId, nextStarred);
      await onRefresh(dashboard.active_profile?.id);
      setActionError(null);
    } catch (err) {
      setActionError(`Star toggle failed: ${err instanceof Error ? err.message : String(err)}`);
    }
  };

  const indepPct = dashboard.analytics?.independent_ratio_pct ?? 100;
  const risingTopic = dashboard.analytics?.topic_momentum?.[0]?.topic;

  return (
    <div style={{ padding: 10 }}>
      <div className="popover-frame" data-testid="quick-popover">
        {/* Header: Profile Selector + Sync + Studio */}
        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
          <select
            className="select"
            style={{ flex: 1, fontWeight: 650 }}
            value={dashboard.active_profile?.id ?? ''}
            onChange={(e) => {
              // Reset time-machine view before switching profiles (matches Studio).
              setTmIndex(null);
              setTmState(null);
              const selected = e.target.value;
              // Persist so the menu bar / desktop widget follow the popover's
              // selection instead of staying pinned to the primary profile.
              void saveSettings({ ...dashboard.settings, active_target_id: selected || null })
                .catch(() => undefined)
                .then(() => onRefresh(selected));
            }}
            aria-label="Select profile"
          >
            {dashboard.profiles.length === 0 && <option value="">No profile yet</option>}
            {dashboard.profiles.map((p) => (
              <option key={p.id} value={p.id}>
                {p.display_name}
              </option>
            ))}
          </select>
          <button className="btn" onClick={handleSync} disabled={syncing} title="Sync citations now">
            {syncing ? '…' : '↻ Sync'}
          </button>
          <button className="btn btn-primary" onClick={openStudioWindow} title="Open Analytics Studio">
            Studio
          </button>
        </div>
        {actionError && (
          <div
            role="alert"
            style={{ fontSize: 11.5, color: '#b91c1c', marginBottom: 6 }}
            data-testid="popover-action-error"
          >
            {actionError}
          </div>
        )}

        {/* All-Time vs 5-Year Summary Card + Histogram */}
        <div className="card" style={{ padding: '12px 14px' }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'baseline' }}>
            <div>
              <div className="metric-label">
                {tmState ? `Snapshot · ${tmState.snapshot.captured_date}` : 'Total Citations'}
              </div>
              <div className="metric-value tnum" style={{ fontSize: 32 }} data-testid="popover-total">
                {(snap?.total_citations ?? 0).toLocaleString()}
                {!tmState && (
                  <span className="delta-pill">
                    {dashboard.delta_30d >= 0 ? `+${dashboard.delta_30d}` : dashboard.delta_30d}{' '}
                    {dashboard.delta_label || '30d'}
                  </span>
                )}
              </div>
            </div>
            <div style={{ textAlign: 'right' }} className="tnum">
              <div style={{ fontSize: 13, fontWeight: 700 }}>
                h-index {snap?.h_index ?? 0}{' '}
                <span style={{ fontSize: 11, fontWeight: 500, color: 'var(--fg-muted)' }}>
                  (5y: {snap?.h_index_5y ?? 0})
                </span>
              </div>
              <div style={{ fontSize: 12, color: 'var(--fg-secondary)' }}>
                i10 {snap?.i10_index ?? 0}{' '}
                <span style={{ fontSize: 11, color: 'var(--fg-muted)' }}>
                  (5y: {snap?.i10_index_5y ?? 0})
                </span>
              </div>
            </div>
          </div>

          {/* All vs 5-Year + Independent Compact Strip */}
          <div
            className="tnum"
            style={{
              display: 'grid',
              gridTemplateColumns: 'repeat(3, 1fr)',
              gap: 6,
              marginTop: 8,
              padding: '6px 8px',
              borderRadius: 8,
              background: 'var(--bg-subtle, rgba(128,128,140,0.08))',
              fontSize: 11,
            }}
          >
            <div>
              <span style={{ color: 'var(--fg-muted)' }}>5y Cites: </span>
              <strong>{(snap?.total_citations_5y ?? 0).toLocaleString()}</strong>
            </div>
            <div>
              <span style={{ color: 'var(--fg-muted)' }}>7d Delta: </span>
              <strong>{dashboard.delta_7d >= 0 ? `+${dashboard.delta_7d}` : dashboard.delta_7d}</strong>
            </div>
            <div style={{ textAlign: 'right' }}>
              <span style={{ color: 'var(--fg-muted)' }}>Indep: </span>
              <strong>{indepPct.toFixed(0)}%</strong>
            </div>
          </div>

          {snap && (
            <div style={{ marginTop: 10 }}>
              <YearlyHistogramSvg yearlyCounts={snap.yearly_counts} compact />
            </div>
          )}
        </div>

        {/* Historical Time-Machine Slider */}
        {points.length > 1 && (
          <div className="card" style={{ padding: '9px 12px' }} data-testid="time-machine-box">
            <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11.5, marginBottom: 4 }}>
              <span style={{ fontWeight: 650 }}>Time Machine</span>
              <span className="tnum" style={{ color: 'var(--fg-secondary)' }}>
                {points[sliderVal]?.captured_date}
                {points[sliderVal]?.is_year_snapshot ? ' (Year Snapshot)' : ''}
              </span>
            </div>
            <input
              type="range"
              min={0}
              max={points.length - 1}
              value={sliderVal}
              onChange={(e) => handleSlider(Number(e.target.value))}
              style={{ width: '100%' }}
              aria-label="Time machine history slider"
            />
          </div>
        )}

        {/* Road to h+1 */}
        {dashboard.analytics && (
          <div
            style={{
              padding: '8px 11px',
              borderRadius: 'var(--radius-ctrl)',
              background: 'var(--emerald-soft)',
              color: 'var(--emerald-text)',
              fontSize: 11.5,
              fontWeight: 650,
            }}
            data-testid="popover-road-h1"
          >
            🎯 {dashboard.analytics.h_index_plan.summary_line}
          </div>
        )}

        {/* Starred & Recently Cited Papers */}
        <div style={{ flex: 1, overflowY: 'auto' }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 5 }}>
            <span className="metric-label">Pinned & Newly Cited Papers</span>
            {risingTopic && (
              <span style={{ fontSize: 10.5, color: 'var(--fg-muted)' }}>Topic: {risingTopic}</span>
            )}
          </div>
          <div className="clean-list">
            {dashboard.all_papers.slice(0, 5).map((p) => (
              <div key={p.id} className="list-row" style={{ padding: '6px 9px' }}>
                <button
                  onClick={() => handleToggleStar(p.id, !p.is_starred)}
                  style={{
                    border: 'none',
                    background: 'transparent',
                    cursor: 'pointer',
                    fontSize: 14,
                    color: p.is_starred ? 'var(--amber)' : 'var(--fg-muted)',
                    padding: 0,
                  }}
                  title={p.is_starred ? 'Unpin paper' : 'Pin paper to widget'}
                >
                  {p.is_starred ? '★' : '☆'}
                </button>
                <div
                  style={{
                    flex: 1,
                    fontSize: 12,
                    fontWeight: 550,
                    whiteSpace: 'nowrap',
                    overflow: 'hidden',
                    textOverflow: 'ellipsis',
                  }}
                  title={p.title}
                >
                  {p.title}
                </div>
                <div className="tnum" style={{ fontSize: 12, fontWeight: 700 }}>
                  {p.citation_count}
                  {p.recent_delta > 0 && (
                    <span style={{ color: 'var(--emerald-text)', marginLeft: 4 }}>+{p.recent_delta}</span>
                  )}
                </div>
              </div>
            ))}
          </div>
        </div>

        {/* Footer: Scholar Profile Link, Last Synced & Author Contact */}
        <div
          style={{
            display: 'flex',
            justifyContent: 'space-between',
            alignItems: 'center',
            fontSize: 11,
            color: 'var(--fg-muted)',
            paddingTop: 2,
            gap: 8,
          }}
        >
          <span>
            {dashboard.active_profile?.last_synced_at
              ? `Synced ${dashboard.active_profile.last_synced_at.slice(0, 16).replace('T', ' ')}`
              : 'Local SQLite ready'}{' '}
            ·{' '}
            <button
              type="button"
              onClick={() => openExternalUrl('https://rabimba.github.io')}
              data-testid="popover-author-link"
              style={{
                border: 'none',
                background: 'transparent',
                padding: 0,
                cursor: 'pointer',
                color: 'var(--fg-secondary)',
                fontSize: 10.5,
                fontWeight: 600,
              }}
              title="Author: Rabimba Karanjai (https://rabimba.github.io)"
            >
              Rabimba Karanjai (rabimba.github.io) ↗
            </button>
          </span>
          {dashboard.active_profile?.scholar_url && (
            <button
              type="button"
              onClick={() => openExternalUrl(dashboard.active_profile!.scholar_url)}
              style={{
                border: 'none',
                background: 'transparent',
                padding: 0,
                cursor: 'pointer',
                color: 'var(--accent)',
                fontSize: 11,
                fontWeight: 650,
              }}
            >
              Google Scholar ↗
            </button>
          )}
        </div>
      </div>
    </div>
  );
};
