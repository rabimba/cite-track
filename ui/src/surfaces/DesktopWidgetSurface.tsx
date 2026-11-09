import React, { useEffect, useState } from 'react';
import { hideWidgetWindow, openStudioWindow, setWidgetPreset, startWidgetDrag } from '../api';
import { SmoothSparklineSvg, YearlyHistogramSvg } from '../components/Charts';
import type { WidgetPreset, WidgetSnapshot } from '../types';

type MetricLens = 0 | 1 | 2 | 3;

const PRESET_CYCLE: WidgetPreset[] = ['compact_card', 'lab_card', 'micro_pill'];

const DragGripIcon: React.FC = () => (
  <svg width="8" height="12" viewBox="0 0 8 12" fill="currentColor" aria-hidden="true">
    <circle cx="2" cy="2.5" r="1" />
    <circle cx="6" cy="2.5" r="1" />
    <circle cx="2" cy="6" r="1" />
    <circle cx="6" cy="6" r="1" />
    <circle cx="2" cy="9.5" r="1" />
    <circle cx="6" cy="9.5" r="1" />
  </svg>
);

export const DesktopWidgetSurface: React.FC<{
  snapshot: WidgetSnapshot;
  initialPreset?: WidgetPreset;
  isDesktopWindow?: boolean;
  onRefresh?: () => Promise<void>;
}> = ({ snapshot, initialPreset = 'compact_card', isDesktopWindow = false, onRefresh }) => {
  const [preset, setPreset] = useState<WidgetPreset>(initialPreset);
  const [lens, setLens] = useState<MetricLens>(0);

  useEffect(() => {
    if (initialPreset) {
      setPreset(initialPreset);
    }
  }, [initialPreset]);

  const cycleLens = () => setLens(((lens + 1) % 4) as MetricLens);

  const handleCycleKey = (e: React.KeyboardEvent) => {
    if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      cycleLens();
    }
  };

  const handleDragMouseDown = (e: React.MouseEvent) => {
    if (!isDesktopWindow || e.button !== 0) return;
    e.stopPropagation();
    void startWidgetDrag();
  };

  const handleCyclePreset = async (e: React.MouseEvent) => {
    e.stopPropagation();
    const idx = PRESET_CYCLE.indexOf(preset);
    const next = PRESET_CYCLE[(idx + 1) % PRESET_CYCLE.length];
    setPreset(next);
    await setWidgetPreset(next);
    if (onRefresh) {
      await onRefresh();
    }
  };

  const handleOpenStudio = (e: React.MouseEvent) => {
    e.stopPropagation();
    void openStudioWindow();
  };

  const handleHideWidget = (e: React.MouseEvent) => {
    e.stopPropagation();
    void hideWidgetWindow();
  };

  const yearlyMap: Record<string, number> = {};
  for (const b of snapshot.yearly_counts ?? []) {
    yearlyMap[b.year] = b.count;
  }

  const renderLensDots = () => (
    <span
      style={{ display: 'inline-flex', gap: 3.5, alignItems: 'center', flexShrink: 0 }}
      data-testid="widget-lens-dots"
    >
      {([0, 1, 2, 3] as MetricLens[]).map((idx) => (
        <span
          key={idx}
          role="button"
          tabIndex={0}
          aria-label={`Switch metric view ${idx + 1} of 4`}
          onClick={(e) => {
            e.stopPropagation();
            setLens(idx);
          }}
          onKeyDown={(e) => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              e.stopPropagation();
              setLens(idx);
            }
          }}
          style={{
            width: idx === lens ? 13 : 5,
            height: 5,
            borderRadius: 999,
            background: idx === lens ? 'var(--emerald-text)' : 'var(--fg-muted)',
            opacity: idx === lens ? 1 : 0.36,
            transition: 'all 150ms ease',
          }}
          title={`Switch metric view ${idx + 1}/4`}
        />
      ))}
    </span>
  );

  const renderUtilityActions = () => {
    if (!isDesktopWindow) return null;
    return (
      <span
        className="widget-utility-actions"
        onMouseDown={(e) => e.stopPropagation()}
        onClick={(e) => e.stopPropagation()}
      >
        <button
          type="button"
          className="widget-icon-btn"
          onClick={handleCyclePreset}
          title="Switch widget layout (Compact / Lab / Pill)"
          aria-label="Switch widget layout"
        >
          ◫
        </button>
        <button
          type="button"
          className="widget-icon-btn"
          onClick={handleOpenStudio}
          title="Open Analytics Studio"
          aria-label="Open Analytics Studio"
        >
          ↗
        </button>
        <button
          type="button"
          className="widget-icon-btn"
          onClick={handleHideWidget}
          title="Hide desktop widget"
          aria-label="Hide desktop widget"
        >
          ✕
        </button>
      </span>
    );
  };

  const renderCardHeader = (titleText: string, pillText: string) => (
    <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6, minHeight: 20 }}>
      <div
        data-tauri-drag-region
        onMouseDown={handleDragMouseDown}
        onClick={(e) => {
          if (isDesktopWindow) e.stopPropagation();
        }}
        style={{
          display: 'flex',
          alignItems: 'center',
          gap: 6,
          flex: 1,
          minWidth: 0,
          cursor: isDesktopWindow ? 'grab' : 'pointer',
        }}
        title={isDesktopWindow ? 'Drag header to move widget' : undefined}
      >
        <span style={{ opacity: 0.42, display: 'inline-flex', alignItems: 'center', flexShrink: 0 }}>
          <DragGripIcon />
        </span>
        <span
          style={{
            fontSize: 12,
            fontWeight: 650,
            color: 'var(--fg-secondary)',
            overflow: 'hidden',
            textOverflow: 'ellipsis',
            whiteSpace: 'nowrap',
          }}
        >
          {titleText}
        </span>
      </div>
      {renderLensDots()}
      <span className="delta-pill" style={{ fontSize: 11, padding: '1.5px 7.5px', flexShrink: 0 }}>
        {pillText}
      </span>
      {renderUtilityActions()}
    </div>
  );

  const papersInLens3 = preset === 'lab_card' ? 4 : 3;

  const widgetElement =
    preset === 'micro_pill' ? (
      <div
        className="native-widget-pill widget-surface-hover tnum"
        data-testid="widget-micro-pill"
        role="button"
        tabIndex={0}
        onClick={cycleLens}
        onKeyDown={handleCycleKey}
        style={{ cursor: 'pointer', userSelect: 'none' }}
        title="Click to switch metric view"
      >
        <span
          data-tauri-drag-region
          onMouseDown={handleDragMouseDown}
          onClick={(e) => {
            if (isDesktopWindow) e.stopPropagation();
          }}
          style={{
            opacity: 0.42,
            display: 'inline-flex',
            alignItems: 'center',
            cursor: isDesktopWindow ? 'grab' : 'pointer',
            flexShrink: 0,
          }}
          title={isDesktopWindow ? 'Drag to reposition widget' : undefined}
        >
          <DragGripIcon />
        </span>

        <div style={{ display: 'flex', alignItems: 'center', gap: 8, flex: 1, minWidth: 0, justifyContent: 'space-between' }}>
          {lens === 0 && (
            <>
              <div style={{ display: 'flex', alignItems: 'center', gap: 7 }}>
                <span style={{ fontSize: 19, fontWeight: 800, letterSpacing: '-0.02em' }}>
                  {snapshot.formatted_total}
                </span>
                {snapshot.delta_30d !== 0 && (
                  <span className="delta-pill" style={{ fontSize: 11, padding: '1px 7px' }}>
                    {snapshot.formatted_delta}
                  </span>
                )}
              </div>
              <SmoothSparklineSvg points={snapshot.sparkline_points} width={54} height={20} />
            </>
          )}
          {lens === 1 && (
            <>
              <span style={{ fontSize: 15, fontWeight: 780, whiteSpace: 'nowrap' }}>
                h {snapshot.h_index} · i10 {snapshot.i10_index}
              </span>
              <span className="delta-pill" style={{ fontSize: 11, padding: '1px 7px' }}>
                5y h{snapshot.h_index_5y ?? snapshot.h_index}
              </span>
            </>
          )}
          {lens === 2 && (
            <>
              <span style={{ fontSize: 15, fontWeight: 780, whiteSpace: 'nowrap' }}>
                {snapshot.current_year_label || 'Year'}: {(snapshot.current_year_citations ?? 0).toLocaleString()}
              </span>
              <span className="delta-pill" style={{ fontSize: 11, padding: '1px 7px' }}>
                {snapshot.formatted_delta}
              </span>
            </>
          )}
          {lens === 3 && (
            <>
              <span style={{ fontSize: 15, fontWeight: 780, whiteSpace: 'nowrap' }}>
                {snapshot.independent_ratio_pct.toFixed(0)}% indep.
              </span>
              <span className="delta-pill" style={{ fontSize: 11, padding: '1px 7px' }}>
                {snapshot.formatted_total}
              </span>
            </>
          )}
        </div>

        {isDesktopWindow && (
          <span
            className="widget-utility-actions"
            onMouseDown={(e) => e.stopPropagation()}
            onClick={(e) => e.stopPropagation()}
          >
            <button
              type="button"
              className="widget-icon-btn"
              onClick={handleCyclePreset}
              title="Expand widget card"
              aria-label="Expand widget card"
            >
              ◫
            </button>
            <button
              type="button"
              className="widget-icon-btn"
              onClick={handleHideWidget}
              title="Hide desktop widget"
              aria-label="Hide desktop widget"
            >
              ✕
            </button>
          </span>
        )}
      </div>
    ) : (
      <div
        className="native-widget-card widget-surface-hover"
        data-testid="widget-card"
        role="button"
        tabIndex={0}
        onClick={cycleLens}
        onKeyDown={handleCycleKey}
        style={{ cursor: 'pointer', userSelect: 'none' }}
        title="Click card to cycle metrics (1–4)"
      >
        {/* LENS 0: ALL CITATIONS & SPARKLINE */}
        {lens === 0 && (
          <>
            {renderCardHeader(snapshot.display_name, snapshot.formatted_delta)}

            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 10 }}>
              <div
                className="tnum"
                style={{ fontSize: 34, fontWeight: 800, letterSpacing: '-0.03em', lineHeight: 1.05 }}
              >
                {snapshot.formatted_total}
              </div>
              <SmoothSparklineSvg points={snapshot.sparkline_points} width={110} height={32} />
            </div>

            <div className="tnum" style={{ display: 'flex', gap: 5, flexWrap: 'nowrap', overflow: 'hidden' }}>
              <span className="widget-stat-chip">h-index {snapshot.h_index}</span>
              <span className="widget-stat-chip">i10 {snapshot.i10_index}</span>
              <span className="widget-stat-chip">{snapshot.independent_ratio_pct.toFixed(0)}% indep.</span>
            </div>

            {preset === 'lab_card' && snapshot.highlighted_papers.length > 0 && (
              <div
                style={{
                  borderTop: '1px solid var(--border-card)',
                  paddingTop: 7,
                  display: 'grid',
                  gap: 4.5,
                }}
              >
                {snapshot.highlighted_papers.slice(0, 3).map((p) => (
                  <div
                    key={p.id}
                    style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, fontSize: 11.5 }}
                  >
                    <span
                      style={{
                        overflow: 'hidden',
                        textOverflow: 'ellipsis',
                        whiteSpace: 'nowrap',
                        flex: 1,
                        color: 'var(--fg-primary)',
                      }}
                    >
                      {p.is_starred ? `★ ${p.title}` : p.title}
                    </span>
                    <strong
                      className="tnum"
                      style={{
                        fontSize: 11.5,
                        flexShrink: 0,
                        color: p.delta > 0 ? 'var(--emerald-text)' : 'var(--fg-secondary)',
                      }}
                    >
                      {p.citations}
                      {p.delta > 0 ? ` (+${p.delta})` : ''}
                    </strong>
                  </div>
                ))}
              </div>
            )}

            <div
              style={{
                display: 'flex',
                justifyContent: 'space-between',
                alignItems: 'center',
                gap: 8,
                fontSize: 11,
                color: 'var(--fg-muted)',
              }}
            >
              <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', flex: 1 }}>
                {snapshot.notable_headline}
              </span>
              <span className="tnum" style={{ fontSize: 10, opacity: 0.65, flexShrink: 0 }}>
                1/4
              </span>
            </div>
          </>
        )}

        {/* LENS 1: IMPACT INDICES (ALL vs 5Y + ROAD TO h+1) */}
        {lens === 1 && (
          <>
            {renderCardHeader('Impact · All vs 5-Year', `i10: ${snapshot.i10_index}`)}

            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 10 }}>
              <div className="tnum" style={{ fontSize: 33, fontWeight: 800, letterSpacing: '-0.03em', lineHeight: 1.05 }}>
                h {snapshot.h_index}
              </div>
              <div className="tnum" style={{ textAlign: 'right', fontSize: 11.5, color: 'var(--fg-secondary)' }}>
                <div style={{ fontWeight: 700, color: 'var(--fg-primary)' }}>
                  5y h{snapshot.h_index_5y ?? snapshot.h_index} · i10 {snapshot.i10_index_5y ?? snapshot.i10_index}
                </div>
                <div>5y cites: {(snapshot.total_citations_5y ?? snapshot.total_citations).toLocaleString()}</div>
              </div>
            </div>

            <div
              style={{
                padding: '5px 9px',
                borderRadius: 6,
                background: 'var(--emerald-soft)',
                color: 'var(--emerald-text)',
                fontSize: 11,
                fontWeight: 650,
                overflow: 'hidden',
                textOverflow: 'ellipsis',
                whiteSpace: 'nowrap',
              }}
            >
              🎯 {snapshot.h_index_road_line}
            </div>

            <div
              style={{
                display: 'flex',
                justifyContent: 'space-between',
                alignItems: 'center',
                fontSize: 11,
                color: 'var(--fg-muted)',
              }}
            >
              <span>{snapshot.independent_ratio_pct.toFixed(1)}% independent citations</span>
              <span className="tnum" style={{ fontSize: 10, opacity: 0.65 }}>
                2/4
              </span>
            </div>
          </>
        )}

        {/* LENS 2: YEARLY VELOCITY & HISTOGRAM */}
        {lens === 2 && (
          <>
            {renderCardHeader(
              `${snapshot.current_year_label || 'Current Year'} Velocity`,
              `${snapshot.formatted_delta} 30d`,
            )}

            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 10 }}>
              <div className="tnum" style={{ fontSize: 32, fontWeight: 800, letterSpacing: '-0.03em', lineHeight: 1.05 }}>
                {(snapshot.current_year_citations ?? 0).toLocaleString()}
              </div>
              <div style={{ flex: 1, maxWidth: 152 }}>
                {Object.keys(yearlyMap).length > 0 ? (
                  <YearlyHistogramSvg yearlyCounts={yearlyMap} compact />
                ) : (
                  <SmoothSparklineSvg points={snapshot.sparkline_points} width={110} height={32} />
                )}
              </div>
            </div>

            <div className="tnum" style={{ display: 'flex', gap: 5, flexWrap: 'nowrap', overflow: 'hidden' }}>
              <span className="widget-stat-chip">
                7d {snapshot.delta_7d >= 0 ? `+${snapshot.delta_7d}` : snapshot.delta_7d}
              </span>
              <span className="widget-stat-chip">30d {snapshot.formatted_delta}</span>
              <span className="widget-stat-chip">Total {snapshot.formatted_total}</span>
            </div>

            <div
              style={{
                display: 'flex',
                justifyContent: 'space-between',
                alignItems: 'center',
                gap: 8,
                fontSize: 11,
                color: 'var(--fg-muted)',
              }}
            >
              <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', flex: 1 }}>
                {snapshot.rising_topic ? `Rising: ${snapshot.rising_topic}` : snapshot.notable_headline}
              </span>
              <span className="tnum" style={{ fontSize: 10, opacity: 0.65, flexShrink: 0 }}>
                3/4
              </span>
            </div>
          </>
        )}

        {/* LENS 3: TOP & NEWLY CITED PAPERS */}
        {lens === 3 && (
          <>
            {renderCardHeader('Top & Newly Cited', `${snapshot.independent_ratio_pct.toFixed(0)}% indep.`)}

            <div style={{ display: 'grid', gap: 5, flex: 1, alignContent: 'center' }}>
              {snapshot.highlighted_papers.length === 0 ? (
                <div style={{ fontSize: 11.5, color: 'var(--fg-muted)' }}>
                  Sync a Scholar profile to view top & newly cited papers.
                </div>
              ) : (
                snapshot.highlighted_papers.slice(0, papersInLens3).map((p) => (
                  <div
                    key={p.id}
                    style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, fontSize: 11.5 }}
                  >
                    <span
                      style={{
                        overflow: 'hidden',
                        textOverflow: 'ellipsis',
                        whiteSpace: 'nowrap',
                        flex: 1,
                      }}
                    >
                      {p.is_starred ? `★ ${p.title}` : p.title}
                    </span>
                    <strong
                      className="tnum"
                      style={{
                        flexShrink: 0,
                        color: p.delta > 0 ? 'var(--emerald-text)' : 'var(--fg-primary)',
                      }}
                    >
                      {p.citations}
                      {p.delta > 0 ? ` (+${p.delta})` : ''}
                    </strong>
                  </div>
                ))
              )}
            </div>

            <div
              style={{
                display: 'flex',
                justifyContent: 'space-between',
                alignItems: 'center',
                fontSize: 10.5,
                color: 'var(--fg-muted)',
              }}
            >
              <span>{snapshot.display_name}</span>
              <span className="tnum" style={{ fontSize: 10, opacity: 0.65 }}>
                4/4
              </span>
            </div>
          </>
        )}
      </div>
    );

  if (isDesktopWindow) {
    return (
      <div className="widget-showcase-wrap" data-testid="desktop-widget-surface">
        {widgetElement}
      </div>
    );
  }

  return (
    <div className="widget-showcase-wrap" data-testid="desktop-widget-surface">
      <div>
        {widgetElement}

        {/* Browser showcase preset switcher (omitted inside the live desktop widget window) */}
        <div style={{ display: 'flex', justifyContent: 'center', gap: 6, marginTop: 12 }}>
          {(['micro_pill', 'compact_card', 'lab_card'] as WidgetPreset[]).map((p) => (
            <button
              key={p}
              className={`btn ${preset === p ? 'btn-primary' : ''}`}
              style={{ fontSize: 11, padding: '3px 9px' }}
              onClick={() => setPreset(p)}
            >
              {p.replace('_', ' ')}
            </button>
          ))}
        </div>
      </div>
    </div>
  );
};
