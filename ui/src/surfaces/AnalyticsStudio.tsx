import React, { useEffect, useState } from 'react';
import {
  addProfiles,
  deleteProfile,
  downloadShareCardPng,
  exportJsonBundle,
  fetchAdaptiveCard,
  fetchLatexMacros,
  fetchShareCardSvg,
  fetchTenureMarkdown,
  importJsonBundle,
  openPopoverWindow,
  openWidgetWindow,
  saveSettings,
  scrubTimeMachine,
  setPaperStarred,
  syncNow,
  upsertGroup,
} from '../api';
import {
  AdaptiveCardPreview,
  IntentDistributionBar,
  TopicMomentumTreemap,
  YearlyHistogramSvg,
} from '../components/Charts';
import type {
  DashboardState,
  MenuBarFormat,
  OsStyle,
  ShareCardTheme,
  ThemeMode,
  TimeMachineState,
  WidgetPreset,
} from '../types';

type StudioTab = 'overview' | 'topics' | 'intelligence' | 'papers' | 'cards' | 'settings';

export const AnalyticsStudio: React.FC<{
  dashboard: DashboardState;
  osStyle: OsStyle;
  setOsStyle: (os: OsStyle) => void;
  themeMode: ThemeMode;
  setThemeMode: (m: ThemeMode) => void;
  onRefresh: (profileId?: string) => Promise<void>;
}> = ({ dashboard, osStyle, setOsStyle, themeMode, setThemeMode, onRefresh }) => {
  const [tab, setTab] = useState<StudioTab>('overview');
  const [syncing, setSyncing] = useState(false);
  const [paperFilter, setPaperFilter] = useState('');
  const [citingFilter, setCitingFilter] = useState('');

  // Onboarding / Add profiles state
  const [batchInput, setBatchInput] = useState('');
  const [adding, setAdding] = useState(false);
  const [groupName, setGroupName] = useState('');
  const [groupMembers, setGroupMembers] = useState<string[]>([]);
  const [groupDedup, setGroupDedup] = useState(true);

  // Time machine state
  const [tmIndex, setTmIndex] = useState<number | null>(null);
  const [tmState, setTmState] = useState<TimeMachineState | null>(null);

  // Share Card, Adaptive Card & Academic Export previews
  const [cardTheme, setCardTheme] = useState<ShareCardTheme>('night');
  const [cardSvg, setCardSvg] = useState<string>('');
  const [adaptiveSize, setAdaptiveSize] = useState<'small' | 'medium' | 'large'>('medium');
  const [adaptiveJson, setAdaptiveJson] = useState<Record<string, unknown> | null>(null);
  const [latexPreview, setLatexPreview] = useState<string>('');
  const [tenurePreview, setTenurePreview] = useState<string>('');

  const activeProfile = dashboard.active_profile;
  const analytics = dashboard.analytics;
  const snap = tmState?.snapshot ?? dashboard.latest_snapshot;

  useEffect(() => {
    if (tab === 'cards' && activeProfile) {
      fetchShareCardSvg(activeProfile.id, cardTheme)
        .then(setCardSvg)
        .catch(() => setCardSvg(''));
      fetchAdaptiveCard(adaptiveSize)
        .then(setAdaptiveJson)
        .catch(() => setAdaptiveJson(null));
      fetchLatexMacros(activeProfile.id)
        .then(setLatexPreview)
        .catch(() => setLatexPreview(''));
      fetchTenureMarkdown(activeProfile.id)
        .then(setTenurePreview)
        .catch(() => setTenurePreview(''));
    }
  }, [tab, activeProfile?.id, cardTheme, adaptiveSize]);

  const handleSync = async () => {
    setSyncing(true);
    try {
      await syncNow(activeProfile?.id);
      setTmIndex(null);
      setTmState(null);
      await onRefresh(activeProfile?.id);
    } finally {
      setSyncing(false);
    }
  };

  const handleAddProfiles = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!batchInput.trim()) return;
    setAdding(true);
    try {
      const added = await addProfiles(batchInput, true);
      setBatchInput('');
      await onRefresh(added[0]?.id);
    } finally {
      setAdding(false);
    }
  };

  const handleCreateGroup = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!groupName.trim() || groupMembers.length === 0) return;
    await upsertGroup(groupName, groupMembers, groupDedup);
    setGroupName('');
    await onRefresh(activeProfile?.id);
  };

  const osLabel = osStyle === 'macos' ? 'macOS Sequoia' : osStyle === 'windows' ? 'Windows 11 Fluent' : 'Linux Adwaita';

  return (
    <div className="studio-shell" data-testid="analytics-studio">
      {/* Native-Styled Sidebar */}
      <aside className="studio-sidebar">
        <div className="sidebar-brand">
          <div className="brand-title">
            <span>◈ CiteTrack</span>
          </div>
          <span className="os-badge" data-testid="os-style-badge">{osStyle}</span>
        </div>

        {/* Active Profile Switcher */}
        {dashboard.profiles.length > 0 && (
          <div style={{ padding: '0 6px 10px' }}>
            <select
              className="select"
              style={{ width: '100%', fontWeight: 650 }}
              value={activeProfile?.id ?? ''}
              onChange={(e) => {
                setTmIndex(null);
                setTmState(null);
                onRefresh(e.target.value);
              }}
              data-testid="studio-profile-select"
            >
              {dashboard.profiles.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.display_name}
                </option>
              ))}
            </select>
          </div>
        )}

        <button
          className={`nav-item ${tab === 'overview' ? 'active' : ''}`}
          onClick={() => setTab('overview')}
          data-testid="nav-overview"
        >
          <span>◎</span> Overview & Milestones
        </button>
        <button
          className={`nav-item ${tab === 'topics' ? 'active' : ''}`}
          onClick={() => setTab('topics')}
          data-testid="nav-topics"
        >
          <span>❖</span> Topic Momentum
        </button>
        <button
          className={`nav-item ${tab === 'intelligence' ? 'active' : ''}`}
          onClick={() => setTab('intelligence')}
          data-testid="nav-intelligence"
        >
          <span>✦</span> Citation Intelligence
        </button>
        <button
          className={`nav-item ${tab === 'papers' ? 'active' : ''}`}
          onClick={() => setTab('papers')}
          data-testid="nav-papers"
        >
          <span>▤</span> Papers & Road to h+1
        </button>
        <button
          className={`nav-item ${tab === 'cards' ? 'active' : ''}`}
          onClick={() => setTab('cards')}
          data-testid="nav-cards"
        >
          <span>▣</span> Share Cards & LaTeX
        </button>
        <button
          className={`nav-item ${tab === 'settings' ? 'active' : ''}`}
          onClick={() => setTab('settings')}
          data-testid="nav-settings"
        >
          <span>⚙</span> Profiles, Labs & Settings
        </button>

        <div style={{ flex: 1 }} />

        {/* Theme & Native OS Preview Bar */}
        <div style={{ padding: '10px 8px 4px', borderTop: '1px solid var(--border-card)', display: 'grid', gap: 6 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', fontSize: 11.5, color: 'var(--fg-muted)' }}>
            <span>{osLabel}</span>
            <button
              className="btn"
              style={{ padding: '3px 8px', fontSize: 11 }}
              onClick={() => setThemeMode(themeMode === 'dark' ? 'light' : 'dark')}
              data-testid="toggle-theme-btn"
            >
              {themeMode === 'dark' ? '☀ Light' : '☾ Dark'}
            </button>
          </div>
          <div style={{ display: 'flex', gap: 4 }}>
            {(['linux', 'macos', 'windows'] as OsStyle[]).map((os) => (
              <button
                key={os}
                className={`btn ${osStyle === os ? 'btn-primary' : ''}`}
                style={{ flex: 1, justifyContent: 'center', padding: '3px 4px', fontSize: 10.5 }}
                onClick={() => setOsStyle(os)}
                data-testid={`switch-os-${os}`}
              >
                {os}
              </button>
            ))}
          </div>
        </div>
      </aside>

      {/* Main Content Area */}
      <main className="studio-main">
        {/* Empty State Onboarding */}
        {!activeProfile ? (
          <div className="card" style={{ maxWidth: 580, margin: '48px auto', padding: 28 }} data-testid="onboarding-card">
            <h1 className="page-title">Welcome to CiteTrack</h1>
            <p className="page-subtitle" style={{ marginBottom: 18 }}>
              Local-first Google Scholar tracking with OpenAlex & Semantic Scholar citation intelligence. Paste one or more Google Scholar profile URLs or IDs (one per line) to begin.
            </p>
            <form onSubmit={handleAddProfiles} style={{ display: 'grid', gap: 12 }}>
              <textarea
                className="textarea"
                rows={4}
                placeholder={'https://scholar.google.com/citations?user=ADA01\nGRACE02'}
                value={batchInput}
                onChange={(e) => setBatchInput(e.target.value)}
                data-testid="onboarding-input"
              />
              <div>
                <button className="btn btn-primary" type="submit" disabled={adding} data-testid="onboarding-submit">
                  {adding ? 'Syncing Scholar & Enriching…' : 'Start Tracking Citations'}
                </button>
              </div>
            </form>
          </div>
        ) : (
          <>
            {/* Studio Header */}
            <header className="studio-topbar">
              <div>
                <h1 className="page-title" data-testid="active-author-name">{activeProfile.display_name}</h1>
                <p className="page-subtitle">
                  {activeProfile.affiliation || 'Google Scholar Profile'} &nbsp;·&nbsp; Menu Bar:{' '}
                  <strong className="tnum" data-testid="menubar-preview-label">{dashboard.menu_bar_label}</strong>
                </p>
              </div>
              <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
                <button
                  className="btn"
                  type="button"
                  onClick={() => openPopoverWindow()}
                  data-testid="open-popover-btn"
                >
                  Quick Popover
                </button>
                <button
                  className="btn"
                  type="button"
                  onClick={() => openWidgetWindow()}
                  data-testid="open-widget-btn"
                >
                  Widget View
                </button>
                <button
                  className="btn btn-primary"
                  onClick={handleSync}
                  disabled={syncing}
                  data-testid="studio-sync-btn"
                >
                  {syncing ? 'Syncing…' : '↻ Sync Now'}
                </button>
              </div>
            </header>

            {/* TAB 1: OVERVIEW */}
            {tab === 'overview' && (
              <div>
                <div className="metric-grid">
                  <div className="card">
                    <div className="metric-label">Total Citations</div>
                    <div className="metric-value tnum" data-testid="hero-total-citations">
                      {(snap?.total_citations ?? 0).toLocaleString()}
                      {!tmState && (
                        <span className="delta-pill" data-testid="hero-delta-30d">
                          {dashboard.delta_30d >= 0 ? `+${dashboard.delta_30d}` : dashboard.delta_30d} 30d
                        </span>
                      )}
                    </div>
                  </div>
                  <div className="card">
                    <div className="metric-label">h-index · Road to h+1</div>
                    <div className="metric-value tnum" data-testid="hero-h-index">
                      {snap?.h_index ?? 0}
                      {analytics && (
                        <span style={{ fontSize: 12.5, fontWeight: 600, color: 'var(--fg-secondary)' }}>
                          → h{analytics.h_index_plan.target_h_index} ({analytics.h_index_plan.minimum_total_citations_needed} cites)
                        </span>
                      )}
                    </div>
                  </div>
                  <div className="card">
                    <div className="metric-label">i10-index</div>
                    <div className="metric-value tnum">{snap?.i10_index ?? 0}</div>
                  </div>
                  <div className="card">
                    <div className="metric-label">Net Independent</div>
                    <div className="metric-value tnum" data-testid="hero-independent-citations">
                      {(analytics?.independent_citations ?? 0).toLocaleString()}
                      <span className="tag">{analytics?.independent_ratio_pct ?? 100}%</span>
                    </div>
                  </div>
                </div>

                {/* Time Machine Scrubber */}
                {dashboard.time_machine_points.length > 1 && (
                  <div className="card" style={{ marginBottom: 16 }} data-testid="studio-time-machine">
                    <div className="section-header" style={{ marginBottom: 6 }}>
                      <h3 className="section-title">
                        Time-Machine History Scrubber{' '}
                        {tmState && (
                          <span className="tag" style={{ marginLeft: 8 }}>
                            Viewing {tmState.snapshot.captured_date}
                          </span>
                        )}
                      </h3>
                      {tmState && (
                        <button
                          className="btn"
                          style={{ padding: '3px 10px', fontSize: 12 }}
                          onClick={() => {
                            setTmIndex(null);
                            setTmState(null);
                          }}
                        >
                          Back to Live
                        </button>
                      )}
                    </div>
                    <input
                      type="range"
                      min={0}
                      max={dashboard.time_machine_points.length - 1}
                      value={tmIndex ?? dashboard.time_machine_points.length - 1}
                      onChange={async (e) => {
                        const idx = Number(e.target.value);
                        setTmIndex(idx);
                        if (idx >= dashboard.time_machine_points.length - 1) {
                          setTmState(null);
                        } else {
                          const pt = dashboard.time_machine_points[idx];
                          if (pt) setTmState(await scrubTimeMachine(pt.snapshot_id));
                        }
                      }}
                      style={{ width: '100%' }}
                      data-testid="studio-tm-slider"
                    />
                  </div>
                )}

                <div className="two-col">
                  <div className="card">
                    <div className="section-header">
                      <h3 className="section-title">Citations Per Year</h3>
                      <span style={{ fontSize: 12, color: 'var(--fg-muted)' }}>Google Scholar Histogram</span>
                    </div>
                    {snap && <YearlyHistogramSvg yearlyCounts={snap.yearly_counts} />}
                  </div>

                  <div className="card" data-testid="notable-events-card">
                    <div className="section-header">
                      <h3 className="section-title">Notable Changes & Milestones</h3>
                      <span className="tag">{dashboard.notable_events.length} events</span>
                    </div>
                    <div className="clean-list">
                      {dashboard.notable_events.length === 0 ? (
                        <div style={{ fontSize: 13, color: 'var(--fg-muted)' }}>
                          Milestones, paper surges (2σ), starred paper citations, and h-index advances appear here automatically.
                        </div>
                      ) : (
                        dashboard.notable_events.slice(0, 5).map((ev) => (
                          <div key={ev.id} className="list-row" style={{ alignItems: 'flex-start', flexDirection: 'column', gap: 3 }}>
                            <div style={{ display: 'flex', width: '100%', justifyContent: 'space-between' }}>
                              <strong style={{ fontSize: 13 }}>{ev.title}</strong>
                              {ev.delta_value > 0 && <span className="delta-pill">+{ev.delta_value}</span>}
                            </div>
                            <div style={{ fontSize: 12, color: 'var(--fg-secondary)' }}>{ev.detail}</div>
                          </div>
                        ))
                      )}
                    </div>
                  </div>
                </div>

                {/* Lab Group Summaries if any exist */}
                {dashboard.groups.length > 0 && (
                  <div className="card" data-testid="lab-groups-overview">
                    <div className="section-header">
                      <h3 className="section-title">Tracked Lab & Collaborator Groups</h3>
                    </div>
                    <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(240px, 1fr))', gap: 12 }}>
                      {dashboard.groups.map((gs) => (
                        <div key={gs.group.id} className="list-row" style={{ flexDirection: 'column', alignItems: 'flex-start' }}>
                          <div style={{ fontWeight: 700, fontSize: 14 }}>{gs.group.name}</div>
                          <div className="tnum" style={{ fontSize: 22, fontWeight: 800 }}>
                            {gs.total_citations.toLocaleString()}{' '}
                            <span className="delta-pill">+{gs.delta_30d} 30d</span>
                          </div>
                          <div style={{ fontSize: 12, color: 'var(--fg-secondary)' }}>
                            {gs.member_count} scholars · {gs.unique_papers_count} unique papers · combined h{gs.combined_h_index}
                          </div>
                        </div>
                      ))}
                    </div>
                  </div>
                )}
              </div>
            )}

            {/* TAB 2: TOPIC MOMENTUM */}
            {tab === 'topics' && analytics && (
              <div>
                <div className="card" style={{ marginBottom: 16 }}>
                  <div className="section-header">
                    <div>
                      <h3 className="section-title">Research Topic Share & 30-Day Velocity</h3>
                      <div style={{ fontSize: 12.5, color: 'var(--fg-secondary)', marginTop: 2 }}>
                        Automatically clustered via OpenAlex scholarly concepts & publication metadata.
                      </div>
                    </div>
                  </div>
                  <TopicMomentumTreemap topics={analytics.topic_momentum} />
                </div>

                <div className="card">
                  <div className="section-header">
                    <h3 className="section-title">Accelerating Topics Ranking</h3>
                  </div>
                  <div className="clean-list">
                    {analytics.topic_momentum.map((tm) => (
                      <div key={tm.topic} className="list-row">
                        <div style={{ flex: 1 }}>
                          <div style={{ fontWeight: 700, fontSize: 13.5 }}>{tm.topic}</div>
                          <div style={{ fontSize: 12, color: 'var(--fg-secondary)' }}>
                            {tm.paper_count} paper(s) · Flagship: <em>{tm.top_paper_title}</em>
                          </div>
                        </div>
                        <div className="tnum" style={{ textAlign: 'right' }}>
                          <div style={{ fontWeight: 750, fontSize: 14 }}>
                            {tm.total_citations.toLocaleString()} cites ({tm.share_pct}%)
                          </div>
                          <div style={{ fontSize: 12, color: 'var(--emerald-text)', fontWeight: 700 }}>
                            30d: {tm.delta_30d >= 0 ? `+${tm.delta_30d}` : tm.delta_30d} &nbsp;·&nbsp; 90d:{' '}
                            {tm.delta_90d >= 0 ? `+${tm.delta_90d}` : tm.delta_90d}
                          </div>
                        </div>
                      </div>
                    ))}
                  </div>
                </div>
              </div>
            )}

            {/* TAB 3: CITATION INTELLIGENCE */}
            {tab === 'intelligence' && analytics && (
              <div>
                <div className="two-col">
                  <div className="card">
                    <div className="section-header">
                      <h3 className="section-title">How Papers Cite Your Work (Semantic Scholar Intents)</h3>
                      <span className="tag">{analytics.influential_citations} Influential</span>
                    </div>
                    <IntentDistributionBar intents={analytics.intent_breakdown} />
                  </div>

                  <div className="card">
                    <div className="section-header">
                      <h3 className="section-title">External Institutional & Geographic Reach</h3>
                    </div>
                    <div className="clean-list">
                      {analytics.top_institutions.length === 0 ? (
                        <div style={{ fontSize: 12.5, color: 'var(--fg-muted)' }}>
                          External citing institutions populate automatically from OpenAlex authorship graphs.
                        </div>
                      ) : (
                        analytics.top_institutions.slice(0, 5).map((inst) => (
                          <div key={inst.institution} className="list-row" style={{ padding: '7px 10px' }}>
                            <span style={{ fontSize: 13, fontWeight: 600 }}>
                              {inst.institution} {inst.country ? `(${inst.country})` : ''}
                            </span>
                            <strong className="tnum" style={{ fontSize: 12.5 }}>
                              {inst.citing_works_count} citing paper{inst.citing_works_count > 1 ? 's' : ''}
                            </strong>
                          </div>
                        ))
                      )}
                    </div>
                  </div>
                </div>

                <div className="card" data-testid="who-cited-me-card">
                  <div className="section-header">
                    <h3 className="section-title">Who Cited Me? — Discovered Citing Publications</h3>
                    <input
                      className="input"
                      placeholder="Filter citing title, author, venue…"
                      value={citingFilter}
                      onChange={(e) => setCitingFilter(e.target.value)}
                      style={{ width: 260 }}
                    />
                  </div>
                  <div className="clean-list">
                    {dashboard.recent_citing_works
                      .filter((cw) => {
                        const q = citingFilter.toLowerCase();
                        return (
                          !q ||
                          cw.title.toLowerCase().includes(q) ||
                          cw.venue.toLowerCase().includes(q) ||
                          cw.authors.join(' ').toLowerCase().includes(q)
                        );
                      })
                      .map((cw) => (
                        <div key={cw.id} className="list-row" style={{ flexDirection: 'column', alignItems: 'flex-start', gap: 4 }}>
                          <div style={{ display: 'flex', width: '100%', justifyContent: 'space-between', gap: 12 }}>
                            <strong style={{ fontSize: 13.5 }}>{cw.title}</strong>
                            <div style={{ display: 'flex', gap: 6, flexShrink: 0 }}>
                              {cw.is_influential && <span className="delta-pill">★ Influential</span>}
                              {cw.intents.map((intent) => (
                                <span key={intent} className="tag">
                                  {intent}
                                </span>
                              ))}
                              {cw.is_self_citation && (
                                <span className="os-badge">Co-Author Self</span>
                              )}
                            </div>
                          </div>
                          <div style={{ fontSize: 12, color: 'var(--fg-secondary)' }}>
                            {cw.authors.join(', ')} {cw.venue ? `· ${cw.venue}` : ''} {cw.pub_year ? `(${cw.pub_year})` : ''}
                          </div>
                          {cw.cited_paper_title && (
                            <div style={{ fontSize: 11.5, color: 'var(--fg-muted)' }}>
                              Cites: <em>{cw.cited_paper_title}</em>
                              {cw.doi_or_url && (
                                <>
                                  {' · '}
                                  <a href={cw.doi_or_url} target="_blank" rel="noreferrer" style={{ color: 'var(--accent)' }}>
                                    Open Source ↗
                                  </a>
                                </>
                              )}
                            </div>
                          )}
                        </div>
                      ))}
                  </div>
                </div>
              </div>
            )}

            {/* TAB 4: PAPERS & ROAD TO h+1 */}
            {tab === 'papers' && analytics && (
              <div>
                <div className="card" style={{ marginBottom: 16 }} data-testid="road-to-h1-card">
                  <div className="section-header">
                    <div>
                      <h3 className="section-title">
                        Road to h-index {analytics.h_index_plan.target_h_index}
                      </h3>
                      <div style={{ fontSize: 12.5, color: 'var(--fg-secondary)', marginTop: 2 }}>
                        {analytics.h_index_plan.summary_line}
                      </div>
                    </div>
                    <span className="delta-pill">
                      {analytics.h_index_plan.papers_already_meeting_target} / {analytics.h_index_plan.target_h_index} papers ready
                    </span>
                  </div>
                  <div className="clean-list">
                    {analytics.h_index_plan.closest_papers.map((cp) => (
                      <div key={cp.paper_id} className="list-row">
                        <span style={{ fontSize: 13, fontWeight: 600 }}>
                          #{cp.rank} &nbsp; {cp.title}
                        </span>
                        <span className="tnum" style={{ fontSize: 12.5, fontWeight: 700 }}>
                          {cp.current_citations} cites &nbsp;
                          <span className="tag">needs +{cp.needed_for_target}</span>
                        </span>
                      </div>
                    ))}
                  </div>
                </div>

                <div className="card">
                  <div className="section-header">
                    <h3 className="section-title">Tracked Publications ({dashboard.all_papers.length})</h3>
                    <input
                      className="input"
                      placeholder="Search papers or venues…"
                      value={paperFilter}
                      onChange={(e) => setPaperFilter(e.target.value)}
                      style={{ width: 250 }}
                    />
                  </div>
                  <div className="clean-list">
                    {dashboard.all_papers
                      .filter(
                        (p) =>
                          !paperFilter ||
                          p.title.toLowerCase().includes(paperFilter.toLowerCase()) ||
                          p.venue.toLowerCase().includes(paperFilter.toLowerCase()),
                      )
                      .map((p) => (
                        <div key={p.id} className="list-row">
                          <button
                            onClick={async () => {
                              await setPaperStarred(p.id, !p.is_starred);
                              await onRefresh(activeProfile.id);
                            }}
                            style={{
                              border: 'none',
                              background: 'transparent',
                              cursor: 'pointer',
                              fontSize: 16,
                              color: p.is_starred ? 'var(--amber)' : 'var(--fg-muted)',
                            }}
                            data-testid={`star-btn-${p.id}`}
                          >
                            {p.is_starred ? '★' : '☆'}
                          </button>
                          <div style={{ flex: 1 }}>
                            <div style={{ fontWeight: 650, fontSize: 13.5 }}>{p.title}</div>
                            <div style={{ fontSize: 12, color: 'var(--fg-secondary)' }}>
                              {p.authors_text} {p.venue ? `· ${p.venue}` : ''} {p.pub_year ? `(${p.pub_year})` : ''}
                            </div>
                            <div style={{ display: 'flex', gap: 6, marginTop: 4, flexWrap: 'wrap' }}>
                              {p.topics.map((t) => (
                                <span key={t.name} className="tag" style={{ fontSize: 10.5 }}>
                                  {t.name}
                                </span>
                              ))}
                            </div>
                          </div>
                          <div className="tnum" style={{ textAlign: 'right' }}>
                            <div style={{ fontSize: 16, fontWeight: 800 }}>
                              {p.citation_count.toLocaleString()}
                              {p.recent_delta > 0 && (
                                <span className="delta-pill" style={{ marginLeft: 6 }}>
                                  +{p.recent_delta}
                                </span>
                              )}
                            </div>
                            <div style={{ fontSize: 11, color: 'var(--fg-muted)' }}>
                              {p.independent_citations} indep.
                            </div>
                          </div>
                        </div>
                      ))}
                  </div>
                </div>
              </div>
            )}

            {/* TAB 5: SHARE CARDS, ADAPTIVE CARDS & LATEX EXPORTS */}
            {tab === 'cards' && (
              <div>
                <div className="card" style={{ marginBottom: 16 }} data-testid="share-card-studio">
                  <div className="section-header">
                    <div>
                      <h3 className="section-title">Milestone "Citation Record" Share Cards</h3>
                      <div style={{ fontSize: 12.5, color: 'var(--fg-secondary)' }}>
                        High-DPI vector & Retina PNG cards rendered natively by CiteTrack Core.
                      </div>
                    </div>
                    <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                      {(['record', 'night', 'gazette', 'certificate', 'glass'] as ShareCardTheme[]).map((th) => (
                        <button
                          key={th}
                          className={`btn ${cardTheme === th ? 'btn-primary' : ''}`}
                          onClick={() => setCardTheme(th)}
                          data-testid={`theme-card-${th}`}
                        >
                          {th}
                        </button>
                      ))}
                      <button
                        className="btn btn-primary"
                        type="button"
                        onClick={() => downloadShareCardPng(activeProfile.id, cardTheme)}
                        data-testid="download-retina-png-btn"
                      >
                        ⬇ Retina PNG
                      </button>
                    </div>
                  </div>
                  <div
                    style={{
                      width: '100%',
                      maxWidth: 760,
                      borderRadius: 14,
                      overflow: 'hidden',
                      border: '1px solid var(--border-card)',
                    }}
                    data-testid="share-card-svg-preview"
                    dangerouslySetInnerHTML={{ __html: cardSvg }}
                  />
                </div>

                <div className="two-col">
                  <div className="card">
                    <div className="section-header">
                      <h3 className="section-title">Windows 11 Adaptive Card v1.6 Widget</h3>
                      <div style={{ display: 'flex', gap: 4 }}>
                        {(['small', 'medium', 'large'] as const).map((sz) => (
                          <button
                            key={sz}
                            className={`btn ${adaptiveSize === sz ? 'btn-primary' : ''}`}
                            style={{ fontSize: 11.5, padding: '4px 9px' }}
                            onClick={() => setAdaptiveSize(sz)}
                            data-testid={`adaptive-size-${sz}`}
                          >
                            {sz}
                          </button>
                        ))}
                      </div>
                    </div>
                    <AdaptiveCardPreview card={adaptiveJson} />
                  </div>

                  <div className="card" data-testid="latex-cv-card">
                    <div className="section-header">
                      <h3 className="section-title">LaTeX CV Macros & Tenure Report</h3>
                    </div>
                    <pre
                      style={{
                        fontFamily: 'var(--font-mono)',
                        fontSize: 11.5,
                        background: 'var(--bg-subtle)',
                        padding: 12,
                        borderRadius: 'var(--radius-ctrl)',
                        overflowX: 'auto',
                        margin: '0 0 12px',
                      }}
                      data-testid="latex-macros-pre"
                    >
                      {latexPreview}
                    </pre>
                    <details>
                      <summary style={{ cursor: 'pointer', fontSize: 12.5, fontWeight: 650 }}>
                        Preview Tenure & Grant Markdown Dossier
                      </summary>
                      <pre
                        style={{
                          fontFamily: 'var(--font-mono)',
                          fontSize: 11,
                          background: 'var(--bg-subtle)',
                          padding: 12,
                          borderRadius: 'var(--radius-ctrl)',
                          overflowX: 'auto',
                          maxHeight: 200,
                        }}
                      >
                        {tenurePreview}
                      </pre>
                    </details>
                  </div>
                </div>
              </div>
            )}

            {/* TAB 6: PROFILES, LAB GROUPS & SETTINGS */}
            {tab === 'settings' && (
              <div className="two-col">
                <div style={{ display: 'grid', gap: 16 }}>
                  <div className="card">
                    <h3 className="section-title" style={{ marginBottom: 8 }}>
                      Add Google Scholar Profiles (Individual or Batch)
                    </h3>
                    <form onSubmit={handleAddProfiles} style={{ display: 'grid', gap: 10 }}>
                      <textarea
                        className="textarea"
                        rows={3}
                        placeholder="Paste Google Scholar profile links or IDs, one per line…"
                        value={batchInput}
                        onChange={(e) => setBatchInput(e.target.value)}
                        data-testid="settings-add-profiles-input"
                      />
                      <div>
                        <button className="btn btn-primary" type="submit" disabled={adding} data-testid="settings-add-profiles-btn">
                          {adding ? 'Adding…' : '+ Add & Sync Profiles'}
                        </button>
                      </div>
                    </form>

                    <div className="clean-list" style={{ marginTop: 14 }}>
                      {dashboard.profiles.map((p) => (
                        <div key={p.id} className="list-row">
                          <div>
                            <div style={{ fontWeight: 650, fontSize: 13 }}>{p.display_name}</div>
                            <div style={{ fontSize: 11.5, color: 'var(--fg-muted)' }}>ID: {p.id}</div>
                          </div>
                          {dashboard.profiles.length > 1 && (
                            <button
                              className="btn"
                              style={{ fontSize: 11.5, padding: '4px 10px' }}
                              onClick={async () => {
                                await deleteProfile(p.id);
                                await onRefresh();
                              }}
                              data-testid={`remove-profile-${p.id}`}
                            >
                              Remove
                            </button>
                          )}
                        </div>
                      ))}
                    </div>
                  </div>

                  <div className="card" data-testid="create-group-card">
                    <h3 className="section-title" style={{ marginBottom: 8 }}>
                      Create Lab / Co-Author Group
                    </h3>
                    <form onSubmit={handleCreateGroup} style={{ display: 'grid', gap: 10 }}>
                      <input
                        className="input"
                        placeholder="e.g. Autonomous Security Lab"
                        value={groupName}
                        onChange={(e) => setGroupName(e.target.value)}
                        data-testid="group-name-input"
                      />
                      <div style={{ display: 'flex', gap: 10, flexWrap: 'wrap', fontSize: 12.5 }}>
                        {dashboard.profiles.map((p) => (
                          <label key={p.id} style={{ display: 'flex', alignItems: 'center', gap: 5 }}>
                            <input
                              type="checkbox"
                              checked={groupMembers.includes(p.id)}
                              onChange={(e) => {
                                setGroupMembers((prev) =>
                                  e.target.checked ? [...prev, p.id] : prev.filter((x) => x !== p.id),
                                );
                              }}
                            />
                            {p.display_name}
                          </label>
                        ))}
                      </div>
                      <label style={{ fontSize: 12.5, display: 'flex', alignItems: 'center', gap: 6 }}>
                        <input
                          type="checkbox"
                          checked={groupDedup}
                          onChange={(e) => setGroupDedup(e.target.checked)}
                        />
                        Deduplicate co-authored shared papers across group members
                      </label>
                      <div>
                        <button className="btn btn-primary" type="submit" data-testid="save-group-btn">
                          Save Lab Group
                        </button>
                      </div>
                    </form>
                  </div>
                </div>

                <div style={{ display: 'grid', gap: 16 }}>
                  <div className="card">
                    <h3 className="section-title" style={{ marginBottom: 12 }}>
                      Menu Bar, Widget & Polite Sync Preferences
                    </h3>
                    <div style={{ display: 'grid', gap: 12, fontSize: 13 }}>
                      <label style={{ display: 'grid', gap: 4 }}>
                        <span style={{ fontWeight: 600 }}>Menu Bar / Top Panel Display Format</span>
                        <select
                          className="select"
                          value={dashboard.settings.menu_bar_format}
                          onChange={async (e) => {
                            await saveSettings({
                              ...dashboard.settings,
                              menu_bar_format: e.target.value as MenuBarFormat,
                            });
                            await onRefresh(activeProfile.id);
                          }}
                          data-testid="menubar-format-select"
                        >
                          <option value="total_and_delta">Total + 30d Delta (1,436 +8)</option>
                          <option value="total_and_h_index">Total + h-index (1,436 · h19)</option>
                          <option value="total_only">Total Count Only (1,436)</option>
                          <option value="delta_only">Delta Only (+8)</option>
                          <option value="minimal_icon_until_change">Quiet Icon Until New Citation</option>
                        </select>
                      </label>

                      <label style={{ display: 'grid', gap: 4 }}>
                        <span style={{ fontWeight: 600 }}>Desktop Widget Preset</span>
                        <select
                          className="select"
                          value={dashboard.settings.widget_preset}
                          onChange={async (e) => {
                            await saveSettings({
                              ...dashboard.settings,
                              widget_preset: e.target.value as WidgetPreset,
                            });
                            await onRefresh(activeProfile.id);
                          }}
                        >
                          <option value="micro_pill">Micro Pill</option>
                          <option value="compact_card">Compact Card</option>
                          <option value="lab_card">Lab & Starred Papers Card</option>
                        </select>
                      </label>

                      <label style={{ display: 'grid', gap: 4 }}>
                        <span style={{ fontWeight: 600 }}>Google Scholar Refresh Schedule</span>
                        <select
                          className="select"
                          value={dashboard.settings.refresh_interval_hours}
                          onChange={async (e) => {
                            await saveSettings({
                              ...dashboard.settings,
                              refresh_interval_hours: Number(e.target.value),
                            });
                            await onRefresh(activeProfile.id);
                          }}
                          data-testid="refresh-interval-select"
                        >
                          <option value={24}>Every 24 hours (Recommended — Polite)</option>
                          <option value={12}>Every 12 hours</option>
                          <option value={6}>Every 6 hours</option>
                        </select>
                      </label>

                      <label style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                        <input
                          type="checkbox"
                          checked={dashboard.settings.launch_at_login}
                          onChange={async (e) => {
                            await saveSettings({
                              ...dashboard.settings,
                              launch_at_login: e.target.checked,
                            });
                            await onRefresh(activeProfile.id);
                          }}
                          data-testid="launch-at-login-checkbox"
                        />
                        <span>Launch CiteTrack automatically at OS login</span>
                      </label>

                      <label style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                        <input
                          type="checkbox"
                          checked={dashboard.settings.widget_locked_click_through}
                          onChange={async (e) => {
                            await saveSettings({
                              ...dashboard.settings,
                              widget_locked_click_through: e.target.checked,
                            });
                            await onRefresh(activeProfile.id);
                          }}
                          data-testid="widget-click-through-checkbox"
                        />
                        <span>Lock Desktop Widget position (click-through input mask)</span>
                      </label>

                      <label style={{ display: 'grid', gap: 4 }}>
                        <span style={{ fontWeight: 600 }}>OpenAlex Polite Pool Email (Optional)</span>
                        <input
                          className="input"
                          placeholder="researcher@university.edu"
                          defaultValue={dashboard.settings.polite_pool_email ?? ''}
                          onBlur={async (e) => {
                            const val = e.target.value.trim();
                            await saveSettings({
                              ...dashboard.settings,
                              polite_pool_email: val ? val : null,
                            });
                            await onRefresh(activeProfile.id);
                          }}
                          data-testid="polite-email-input"
                        />
                      </label>
                    </div>
                  </div>

                  <div className="card">
                    <h3 className="section-title" style={{ marginBottom: 8 }}>
                      Local Storage & Lossless Data Portability
                    </h3>
                    <div style={{ fontSize: 12.5, color: 'var(--fg-secondary)', marginBottom: 12 }}>
                      100% local SQLite database ({(dashboard.db_size_bytes / 1024).toFixed(1)} KB). Export or merge-import full citation histories without overwriting non-overlapping dates.
                    </div>
                    <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                      <button
                        className="btn"
                        onClick={async () => {
                          const data = await exportJsonBundle();
                          const blob = new Blob([data], { type: 'application/json' });
                          const url = URL.createObjectURL(blob);
                          const a = document.createElement('a');
                          a.href = url;
                          a.download = 'citetrack-history.json';
                          a.click();
                        }}
                        data-testid="export-json-btn"
                      >
                        ⬇ Export Portable JSON
                      </button>
                      <label className="btn" style={{ cursor: 'pointer' }}>
                        ⬆ Merge-Import JSON
                        <input
                          type="file"
                          accept=".json"
                          style={{ display: 'none' }}
                          data-testid="import-json-input"
                          onChange={async (e) => {
                            const f = e.target.files?.[0];
                            if (!f) return;
                            const txt = await f.text();
                            await importJsonBundle(txt);
                            await onRefresh();
                          }}
                        />
                      </label>
                    </div>
                  </div>
                </div>
              </div>
            )}
          </>
        )}
      </main>
    </div>
  );
};
