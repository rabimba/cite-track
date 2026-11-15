import React from 'react';
import type { IntentBreakdown, TopicMomentum } from '../types';

export const SmoothSparklineSvg: React.FC<{
  points: number[];
  width?: number;
  height?: number;
}> = ({ points, width = 120, height = 36 }) => {
  const gradientId = React.useId();
  if (!points || points.length < 2) return null;
  const pad = 4;
  const stepX = (width - pad * 2) / (points.length - 1);
  const coords = points.map((v, i) => {
    const clamped = Math.max(0, Math.min(1, v));
    return {
      x: pad + i * stepX,
      y: height - pad - clamped * (height - pad * 2),
    };
  });

  let d = `M ${coords[0].x.toFixed(1)} ${coords[0].y.toFixed(1)}`;
  for (let i = 1; i < coords.length; i++) {
    const prev = coords[i - 1];
    const curr = coords[i];
    const midX = ((prev.x + curr.x) * 0.5).toFixed(1);
    d += ` C ${midX} ${prev.y.toFixed(1)}, ${midX} ${curr.y.toFixed(1)}, ${curr.x.toFixed(1)} ${curr.y.toFixed(1)}`;
  }

  const last = coords[coords.length - 1];
  const areaD = `${d} L ${last.x.toFixed(1)} ${height - pad} L ${coords[0].x.toFixed(1)} ${height - pad} Z`;

  return (
    <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} aria-label="Citation momentum sparkline">
      <defs>
        <linearGradient id={gradientId} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor="var(--emerald)" stopOpacity="0.26" />
          <stop offset="100%" stopColor="var(--emerald)" stopOpacity="0.0" />
        </linearGradient>
      </defs>
      <path d={areaD} fill={`url(#${gradientId})`} />
      <path d={d} fill="none" stroke="var(--emerald)" strokeWidth="1.85" strokeLinecap="round" />
      <circle cx={last.x} cy={last.y} r="2.8" fill="var(--emerald)" />
    </svg>
  );
};

export const YearlyHistogramSvg: React.FC<{
  yearlyCounts: Record<string, number>;
  compact?: boolean;
}> = ({ yearlyCounts, compact = false }) => {
  // Sort by year key first so "last 8" is the most recent 8 years regardless
  // of key insertion order.
  const entries = Object.entries(yearlyCounts)
    .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
    .slice(-8);
  if (entries.length === 0) {
    return <div style={{ fontSize: 12.5, color: 'var(--fg-muted)' }}>No yearly history yet</div>;
  }
  const maxVal = Math.max(1, ...entries.map(([, v]) => v));
  const h = compact ? 92 : 176;
  const barMaxH = compact ? 58 : 132;
  const w = compact ? 344 : 520;
  const gap = compact ? 8 : 14;
  const barW = Math.max(16, (w - gap * (entries.length - 1)) / entries.length);

  return (
    <svg width="100%" viewBox={`0 0 ${w} ${h}`} className="tnum" data-testid="yearly-histogram">
      {entries.map(([year, count], idx) => {
        const bh = Math.max(5, (count / maxVal) * barMaxH);
        const x = idx * (barW + gap);
        const y = h - 24 - bh;
        const isLatest = idx === entries.length - 1;
        return (
          <g key={year}>
            <rect
              x={x}
              y={y}
              width={barW}
              height={bh}
              rx={compact ? 4 : 6}
              fill={isLatest ? 'var(--emerald)' : 'var(--accent)'}
              opacity={isLatest ? 0.92 : 0.72}
            />
            {!compact && (
              <text
                x={x + barW / 2}
                y={y - 6}
                textAnchor="middle"
                fontSize="11.5"
                fontWeight="650"
                fill="var(--fg-secondary)"
              >
                {count}
              </text>
            )}
            <text
              x={x + barW / 2}
              y={h - 6}
              textAnchor="middle"
              fontSize={compact ? '10.5' : '12'}
              fill="var(--fg-muted)"
            >
              {compact ? `'${year.slice(-2)}` : year}
            </text>
          </g>
        );
      })}
    </svg>
  );
};

const TOPIC_PALETTE = ['#0ea5e9', '#10b981', '#6366f1', '#f59e0b', '#ec4899', '#14b8a6'];

export const TopicMomentumTreemap: React.FC<{ topics: TopicMomentum[]; deltaLabel?: string }> = ({ topics, deltaLabel }) => {
  const items = topics.slice(0, 6);
  if (items.length === 0) {
    return <div style={{ color: 'var(--fg-muted)', fontSize: 13 }}>Sync a profile to visualize research topic momentum.</div>;
  }

  const totalWeight = Math.max(
    1,
    items.reduce((acc, t) => acc + Math.max(1, t.total_citations), 0),
  );

  // Clean 2-row proportional strip treemap layout
  const W = 680;
  const H = 228;
  const splitIdx = Math.max(1, Math.ceil(items.length / 2));
  const row1 = items.slice(0, splitIdx);
  const row2 = items.slice(splitIdx);
  const row1Sum = row1.reduce((a, t) => a + Math.max(1, t.total_citations), 0);
  const row1H = row2.length === 0 ? H : Math.max(96, Math.min(H - 84, (row1Sum / totalWeight) * H));
  const row2H = H - row1H - 6;

  const layoutRow = (row: TopicMomentum[], yOffset: number, rowHeight: number, colorOffset: number) => {
    const rSum = Math.max(1, row.reduce((a, t) => a + Math.max(1, t.total_citations), 0));
    let curX = 0;
    return row.map((t, i) => {
      const frac = Math.max(1, t.total_citations) / rSum;
      const cellW = i === row.length - 1 ? W - curX : Math.max(80, frac * W - 6);
      const rect = {
        topic: t,
        x: curX,
        y: yOffset,
        w: Math.max(40, cellW),
        h: rowHeight,
        color: TOPIC_PALETTE[(colorOffset + i) % TOPIC_PALETTE.length],
      };
      curX += cellW + 6;
      return rect;
    });
  };

  const cells = [
    ...layoutRow(row1, 0, row1H, 0),
    ...(row2.length > 0 ? layoutRow(row2, row1H + 6, row2H, row1.length) : []),
  ];

  return (
    <svg width="100%" viewBox={`0 0 ${W} ${H}`} data-testid="topic-treemap">
      {cells.map((c) => (
        <g key={c.topic.topic}>
          <rect
            x={c.x}
            y={c.y}
            width={c.w}
            height={c.h}
            rx={10}
            fill={c.color}
            fillOpacity={0.14}
            stroke={c.color}
            strokeOpacity={0.45}
            strokeWidth={1.2}
          />
          <text
            x={c.x + 14}
            y={c.y + 26}
            fontSize="13.5"
            fontWeight="700"
            fill="var(--fg-primary)"
          >
            {c.topic.topic.length > Math.floor(c.w / 7.5)
              ? `${c.topic.topic.slice(0, Math.max(8, Math.floor(c.w / 8)))}…`
              : c.topic.topic}
          </text>
          <text
            x={c.x + 14}
            y={c.y + 50}
            fontSize="20"
            fontWeight="800"
            fill="var(--fg-primary)"
          >
            {c.topic.total_citations.toLocaleString()}
          </text>
          {c.topic.delta_30d > 0 && (
            <text
              x={c.x + 14}
              y={c.y + 72}
              fontSize="12"
              fontWeight="700"
              fill="var(--emerald-text)"
            >
              +{c.topic.delta_30d} in {deltaLabel || '30d'} ({c.topic.share_pct}%)
            </text>
          )}
        </g>
      ))}
    </svg>
  );
};

export const IntentDistributionBar: React.FC<{ intents: IntentBreakdown }> = ({ intents }) => {
  const segments = [
    { label: 'Methodology / Uses', count: intents.methodology, color: '#10b981' },
    { label: 'Extends / Builds Upon', count: intents.extends, color: '#0ea5e9' },
    { label: 'Background Context', count: intents.background, color: '#6366f1' },
    { label: 'General / Unclassified', count: intents.uncategorized, color: '#94a3b8' },
  ];
  const sum = Math.max(1, segments.reduce((a, s) => a + s.count, 0));

  return (
    <div data-testid="intent-breakdown">
      <div
        style={{
          display: 'flex',
          height: 12,
          borderRadius: 999,
          overflow: 'hidden',
          background: 'var(--bg-subtle)',
          marginBottom: 12,
        }}
      >
        {segments.map((s) =>
          s.count > 0 ? (
            <div
              key={s.label}
              style={{
                width: `${(s.count / sum) * 100}%`,
                background: s.color,
              }}
              title={`${s.label}: ${s.count}`}
            />
          ) : null,
        )}
      </div>
      <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
        {segments.map((s) => (
          <div key={s.label} style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 12.5 }}>
            <span
              style={{
                width: 9,
                height: 9,
                borderRadius: 99,
                background: s.color,
                display: 'inline-block',
              }}
            />
            <span style={{ color: 'var(--fg-secondary)', flex: 1 }}>{s.label}</span>
            <strong className="tnum">{s.count}</strong>
          </div>
        ))}
      </div>
    </div>
  );
};

export const AdaptiveCardPreview: React.FC<{ card: Record<string, unknown> | null }> = ({ card }) => {
  if (!card) return null;
  const body = (card.body as Array<Record<string, unknown>>) || [];
  const actions = (card.actions as Array<Record<string, unknown>>) || [];

  const renderNode = (node: Record<string, unknown>, idx: number): React.ReactNode => {
    const t = node.type as string;
    if (t === 'TextBlock') {
      const size = node.size as string;
      const fontSize =
        size === 'ExtraLarge' ? 30 : size === 'Large' ? 20 : size === 'Medium' ? 14.5 : 12;
      const color =
        node.color === 'good'
          ? 'var(--emerald-text)'
          : node.isSubtle
            ? 'var(--fg-secondary)'
            : 'var(--fg-primary)';
      return (
        <div
          key={idx}
          className="tnum"
          style={{
            fontSize,
            fontWeight: node.weight === 'Bolder' ? 750 : 500,
            color,
            marginTop: node.spacing === 'None' ? 0 : 4,
          }}
        >
          {String(node.text ?? '')}
        </div>
      );
    }
    if (t === 'ColumnSet') {
      const cols = (node.columns as Array<Record<string, unknown>>) || [];
      return (
        <div
          key={idx}
          style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12, marginTop: 6 }}
        >
          {cols.map((col, ci) => (
            <div key={ci} style={{ flex: col.width === 'stretch' ? 1 : '0 0 auto' }}>
              {((col.items as Array<Record<string, unknown>>) || []).map(renderNode)}
            </div>
          ))}
        </div>
      );
    }
    if (t === 'FactSet') {
      const facts = (node.facts as Array<{ title: string; value: string }>) || [];
      return (
        <div key={idx} style={{ marginTop: 8, display: 'grid', gap: 4, fontSize: 12 }}>
          {facts.map((f, fi) => (
            <div key={fi} style={{ display: 'flex', justifyContent: 'space-between', gap: 8 }}>
              <span style={{ color: 'var(--fg-secondary)' }}>{f.title}</span>
              <strong className="tnum">{f.value}</strong>
            </div>
          ))}
        </div>
      );
    }
    if (t === 'Container') {
      return (
        <div
          key={idx}
          style={{
            marginTop: 10,
            paddingTop: 8,
            borderTop: node.separator ? '1px solid var(--border-card)' : undefined,
          }}
        >
          {((node.items as Array<Record<string, unknown>>) || []).map(renderNode)}
        </div>
      );
    }
    return null;
  };

  return (
    <div
      data-testid="win11-adaptive-card-preview"
      style={{
        padding: 16,
        borderRadius: 10,
        background: 'var(--bg-subtle)',
        border: '1px solid var(--border-card)',
        maxWidth: 360,
      }}
    >
      {body.map(renderNode)}
      {actions.length > 0 && (
        <div style={{ display: 'flex', gap: 8, marginTop: 12 }}>
          {actions.map((a, i) => (
            <span key={i} className="btn" style={{ fontSize: 11.5, padding: '4px 10px' }}>
              {String(a.title)}
            </span>
          ))}
        </div>
      )}
    </div>
  );
};
