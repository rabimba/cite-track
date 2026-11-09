import React, { useState } from 'react';
import { SmoothSparklineSvg, YearlyHistogramSvg } from '../components/Charts';
import type { WidgetPreset, WidgetSnapshot } from '../types';

type MetricLens = 0 | 1 | 2 | 3;

export const DesktopWidgetSurface: React.FC<{
  snapshot: WidgetSnapshot;
  initialPreset?: WidgetPreset;
}> = ({ snapshot, initialPreset = 'compact_card' }) => {
  const [preset, setPreset] = useState<WidgetPreset>(initialPreset);
  const [lens, setLens] = useState<MetricLens>(0);

  const cycleLens = () => setLens(((lens + 1) % 4) as MetricLens);

  const handleCycleKey = (e: React.KeyboardEvent) => {
    if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      cycleLens();
    }
  };

  const yearlyMap: Record<string, number> = {};
  for (const b of snapshot.yearly_counts ?? []) {
    yearlyMap[b.year] = b.count;
  }

  const renderLensDots = () => (
    <span
      style={{ display: 'inline-flex', gap: 4, alignItems: 'center' }}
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
            width: 6,
            height: 6,
            borderRadius: 999,
            background: idx === lens ? 'var(--emerald-text)' : 'var(--fg-muted)',
            opacity: idx === lens ? 1 : 0.4,
            transition: 'all 140ms ease',
          }}
          title={`Switch metric view ${idx + 1}/4`}
        />
      ))}
    </span>
  );

  return (
    <div className="widget-showcase-wrap" data-testid="desktop-widget-surface">
      <div>
        {preset === 'micro_pill' ? (
          <div
            className="native-widget-pill tnum"
            data-testid="widget-micro-pill"
            role="button"
            tabIndex={0}
            onClick={cycleLens}
            onKeyDown={handleCycleKey}
            style={{ cursor: 'pointer', userSelect: 'none' }}
            title="Click to switch metric view"
          >
            {lens === 0 && (
              <>
                <span style={{ fontSize: 21, fontWeight: 800 }}>{snapshot.formatted_total}</span>
                {snapshot.delta_30d !== 0 && <span className="delta-pill">{snapshot.formatted_delta}</span>}
                <SmoothSparklineSvg points={snapshot.sparkline_points} width={68} height={24} />
              </>
            )}
            {lens === 1 && (
              <>
                <span style={{ fontSize: 18, fontWeight: 800 }}>
                  h {snapshot.h_index} · i10 {snapshot.i10_index}
                </span>
                <span className="delta-pill">5y h{snapshot.h_index_5y ?? snapshot.h_index}</span>
              </>
            )}
            {lens === 2 && (
              <>
                <span style={{ fontSize: 18, fontWeight: 800 }}>
                  {snapshot.current_year_label || 'Year'}: {(snapshot.current_year_citations ?? 0).toLocaleString()}
                </span>
                <span className="delta-pill">{snapshot.formatted_delta} 30d</span>
              </>
            )}
            {lens === 3 && (
              <>
                <span style={{ fontSize: 18, fontWeight: 800 }}>
                  {snapshot.independent_ratio_pct.toFixed(1)}% indep.
                </span>
                <span className="delta-pill">{snapshot.formatted_total}</span>
              </>
            )}
          </div>
        ) : (
          <div
            className="native-widget-card"
            data-testid="widget-card"
            role="button"
            tabIndex={0}
            onClick={cycleLens}
            onKeyDown={handleCycleKey}
            style={{ cursor: 'pointer', userSelect: 'none' }}
            title="Click widget to switch metrics (1–4)"
          >
            {/* LENS 0: ALL CITATIONS & SPARKLINE */}
            {lens === 0 && (
              <>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                  <span
                    data-tauri-drag-region
                    onClick={(e) => e.stopPropagation()}
                    style={{
                      cursor: 'grab',
                      opacity: 0.45,
                      fontSize: 12,
                      paddingRight: 2,
                    }}
                    title="Drag to reposition widget on desktop"
                  >
                    ⠿
                  </span>
                  <span
                    style={{
                      fontSize: 12.5,
                      fontWeight: 650,
                      color: 'var(--fg-secondary)',
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                      whiteSpace: 'nowrap',
                      flex: 1,
                    }}
                  >
                    {snapshot.display_name}
                  </span>
                  {renderLensDots()}
                  <span className="delta-pill">{snapshot.formatted_delta}</span>
                </div>

                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
                  <div className="tnum" style={{ fontSize: 38, fontWeight: 850, letterSpacing: '-0.03em' }}>
                    {snapshot.formatted_total}
                  </div>
                  <SmoothSparklineSvg points={snapshot.sparkline_points} width={116} height={36} />
                </div>

                <div className="tnum" style={{ fontSize: 12, fontWeight: 600, color: 'var(--fg-secondary)' }}>
                  h-index {snapshot.h_index} &nbsp;·&nbsp; i10 {snapshot.i10_index} &nbsp;·&nbsp;{' '}
                  {snapshot.independent_ratio_pct.toFixed(1)}% indep.
                </div>

                {preset === 'lab_card' && snapshot.highlighted_papers.length > 0 && (
                  <div
                    style={{
                      borderTop: '1px solid var(--border-card)',
                      paddingTop: 8,
                      marginTop: 2,
                      display: 'grid',
                      gap: 5,
                    }}
                  >
                    {snapshot.highlighted_papers.slice(0, 3).map((p) => (
                      <div
                        key={p.id}
                        style={{ display: 'flex', justifyContent: 'space-between', gap: 8, fontSize: 11.5 }}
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
                          style={{ color: p.delta > 0 ? 'var(--emerald-text)' : 'var(--fg-primary)' }}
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
                    fontSize: 11.5,
                    color: 'var(--fg-muted)',
                    marginTop: 2,
                  }}
                >
                  <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', flex: 1 }}>
                    {snapshot.notable_headline}
                  </span>
                  <span style={{ fontSize: 10, opacity: 0.7 }}>Click to cycle</span>
                </div>
              </>
            )}

            {/* LENS 1: IMPACT INDICES (ALL vs 5Y + ROAD TO h+1) */}
            {lens === 1 && (
              <>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                  <span style={{ fontSize: 12.5, fontWeight: 650, color: 'var(--fg-secondary)', flex: 1 }}>
                    Impact · All vs 5-Year
                  </span>
                  {renderLensDots()}
                  <span className="delta-pill">i10: {snapshot.i10_index}</span>
                </div>

                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
                  <div className="tnum" style={{ fontSize: 36, fontWeight: 850, letterSpacing: '-0.03em' }}>
                    h {snapshot.h_index}
                  </div>
                  <div className="tnum" style={{ textAlign: 'right', fontSize: 12, color: 'var(--fg-secondary)' }}>
                    <div style={{ fontWeight: 700, color: 'var(--fg-primary)' }}>
                      5y h-index {snapshot.h_index_5y ?? snapshot.h_index} · i10 {snapshot.i10_index_5y ?? snapshot.i10_index}
                    </div>
                    <div>5y cites: {(snapshot.total_citations_5y ?? snapshot.total_citations).toLocaleString()}</div>
                  </div>
                </div>

                <div
                  style={{
                    padding: '6px 10px',
                    borderRadius: 9,
                    background: 'var(--emerald-soft)',
                    color: 'var(--emerald-text)',
                    fontSize: 11.5,
                    fontWeight: 650,
                    overflow: 'hidden',
                    textOverflow: 'ellipsis',
                    whiteSpace: 'nowrap',
                  }}
                >
                  🎯 {snapshot.h_index_road_line}
                </div>

                <div style={{ fontSize: 11.5, color: 'var(--fg-muted)' }}>
                  {snapshot.independent_ratio_pct.toFixed(1)}% independent (non-self) citations
                </div>
              </>
            )}

            {/* LENS 2: YEARLY VELOCITY & HISTOGRAM */}
            {lens === 2 && (
              <>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                  <span style={{ fontSize: 12.5, fontWeight: 650, color: 'var(--fg-secondary)', flex: 1 }}>
                    {snapshot.current_year_label || 'Current Year'} Velocity
                  </span>
                  {renderLensDots()}
                  <span className="delta-pill">{snapshot.formatted_delta} 30d</span>
                </div>

                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
                  <div className="tnum" style={{ fontSize: 36, fontWeight: 850, letterSpacing: '-0.03em' }}>
                    {(snapshot.current_year_citations ?? 0).toLocaleString()}
                  </div>
                  <div style={{ flex: 1, maxWidth: 165 }}>
                    {Object.keys(yearlyMap).length > 0 ? (
                      <YearlyHistogramSvg yearlyCounts={yearlyMap} compact />
                    ) : (
                      <SmoothSparklineSvg points={snapshot.sparkline_points} width={116} height={36} />
                    )}
                  </div>
                </div>

                <div className="tnum" style={{ fontSize: 12, fontWeight: 600, color: 'var(--fg-secondary)' }}>
                  7d: {snapshot.delta_7d >= 0 ? `+${snapshot.delta_7d}` : snapshot.delta_7d} &nbsp;·&nbsp; 30d:{' '}
                  {snapshot.formatted_delta} &nbsp;·&nbsp; Total: {snapshot.formatted_total}
                </div>

                <div
                  style={{
                    fontSize: 11.5,
                    color: 'var(--fg-muted)',
                    overflow: 'hidden',
                    textOverflow: 'ellipsis',
                    whiteSpace: 'nowrap',
                  }}
                >
                  {snapshot.rising_topic ? `Rising Topic: ${snapshot.rising_topic}` : snapshot.notable_headline}
                </div>
              </>
            )}

            {/* LENS 3: TOP & NEWLY CITED PAPERS */}
            {lens === 3 && (
              <>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                  <span style={{ fontSize: 12.5, fontWeight: 650, color: 'var(--fg-secondary)', flex: 1 }}>
                    Top & Newly Cited
                  </span>
                  {renderLensDots()}
                  <span className="delta-pill">{snapshot.independent_ratio_pct.toFixed(0)}% indep.</span>
                </div>

                <div style={{ display: 'grid', gap: 6, marginTop: 2 }}>
                  {snapshot.highlighted_papers.slice(0, 4).map((p) => (
                    <div
                      key={p.id}
                      style={{ display: 'flex', justifyContent: 'space-between', gap: 8, fontSize: 11.5 }}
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
                        style={{ color: p.delta > 0 ? 'var(--emerald-text)' : 'var(--fg-primary)' }}
                      >
                        {p.citations}
                        {p.delta > 0 ? ` (+${p.delta})` : ''}
                      </strong>
                    </div>
                  ))}
                </div>
              </>
            )}
          </div>
        )}

        {/* Quiet preset switcher for previewing all 3 minimal widget forms */}
        <div style={{ display: 'flex', justifyContent: 'center', gap: 6, marginTop: 14 }}>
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
