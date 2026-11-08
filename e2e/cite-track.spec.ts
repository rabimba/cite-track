import { expect, test } from '@playwright/test';
import { spawn, type ChildProcess } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const MOCK_PORT = 18940;
const STUDIO_PORT = 18941;

let mockProc: ChildProcess | null = null;
let studioProc: ChildProcess | null = null;
let tempDataDir = '';

async function waitForHttp(url: string, timeoutMs = 15_000) {
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
    try {
      const r = await fetch(url);
      if (r.ok) return;
    } catch {
      // retry
    }
    await new Promise((r) => setTimeout(r, 150));
  }
  throw new Error(`Timed out waiting for ${url}`);
}

test.describe.serial('CiteTrack Comprehensive Multi-OS E2E Suite', () => {
  test.beforeAll(async () => {
    tempDataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'citetrack-pw-'));
    fs.mkdirSync('test-results/visual', { recursive: true });

    const binPath = path.resolve('target/debug/citetrack');
    const uiDist = path.resolve('ui/dist');

    mockProc = spawn(binPath, ['serve-mock', '--port', String(MOCK_PORT)], {
      stdio: 'ignore',
    });
    await waitForHttp(`http://127.0.0.1:${MOCK_PORT}/health`);

    studioProc = spawn(
      binPath,
      ['serve-studio', '--port', String(STUDIO_PORT), '--ui-dir', uiDist],
      {
        env: {
          ...process.env,
          CITETRACK_DATA_DIR: tempDataDir,
          CITETRACK_SCHOLAR_BASE_URL: `http://127.0.0.1:${MOCK_PORT}`,
          CITETRACK_OPENALEX_BASE_URL: `http://127.0.0.1:${MOCK_PORT}`,
          CITETRACK_S2_BASE_URL: `http://127.0.0.1:${MOCK_PORT}`,
        },
        stdio: 'ignore',
      },
    );
    await waitForHttp(`http://127.0.0.1:${STUDIO_PORT}/api/health`);
  });

  test.afterAll(async () => {
    mockProc?.kill('SIGTERM');
    studioProc?.kill('SIGTERM');
    if (tempDataDir) {
      fs.rmSync(tempDataDir, { recursive: true, force: true });
    }
  });

  test('1. Onboarding empty state, batch Scholar URL/ID seeding & initial paper starring', async ({
    page,
  }) => {
    await page.goto('/?os=linux&theme=dark');
    await expect(page.getByTestId('onboarding-card')).toBeVisible();

    const addRes = await fetch(`http://127.0.0.1:${STUDIO_PORT}/api/profiles/add`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        input: 'https://scholar.google.com/citations?user=ADA01\nGRACE02',
        sync_immediately: true,
        override_date: '2026-10-15',
      }),
    });
    expect(addRes.ok).toBeTruthy();

    await page.reload();
    await expect(page.getByTestId('active-author-name')).toHaveText('Dr. Ada Lovelace');
    await expect(page.getByTestId('hero-total-citations')).toContainText('1,428');
    await expect(page.getByTestId('hero-h-index')).toContainText('18');

    await page.getByTestId('nav-papers').click();
    await expect(page.getByTestId('road-to-h1-card')).toContainText('Road to h-index 19');
    await page.getByTestId('star-btn-ADA01:P1').click();
    await expect(page.getByTestId('star-btn-ADA01:P1')).toHaveText('★');
  });

  test('2. Lab Group deduplication math, Day 2 sync milestones & 3-OS native visual styles', async ({
    page,
  }) => {
    await page.goto('/?surface=studio&os=linux&theme=dark');
    await page.getByTestId('nav-settings').click();
    await page.getByTestId('group-name-input').fill('Autonomous Security Lab');
    const checkboxes = page.getByTestId('create-group-card').locator('input[type="checkbox"]');
    await checkboxes.nth(0).check();
    await checkboxes.nth(1).check();
    await page.getByTestId('save-group-btn').click();

    await fetch(`http://127.0.0.1:${MOCK_PORT}/admin/set-day?day=2`, { method: 'POST' });
    await fetch(`http://127.0.0.1:${STUDIO_PORT}/api/sync`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ override_date: '2026-11-06' }),
    });

    await page.getByTestId('nav-overview').click();
    await page.reload();
    await expect(page.getByTestId('hero-total-citations')).toContainText('1,436');
    await expect(page.getByTestId('hero-delta-30d')).toContainText('+8 30d');
    await expect(page.getByTestId('hero-h-index')).toContainText('19');

    // Verify all 4 notable event categories
    const eventsCard = page.getByTestId('notable-events-card');
    await expect(eventsCard).toContainText('h-index Advanced to 19!');
    await expect(eventsCard).toContainText('New i10 Paper!');
    await expect(eventsCard).toContainText('Starred Paper Cited (+5)');
    await expect(eventsCard).toContainText('Citation Surge (+5)');

    // Verify exact shared-paper deduplication math:
    // Ada papers sum = 317 + 185 + 19 + 19 + 11 = 551; Grace papers = 99 (shared P1, max=317) + 66 = 165 -> deduplicated = 551 + 66 = 617 across 6 unique papers!
    const groupCard = page.getByTestId('lab-groups-overview');
    await expect(groupCard).toContainText('Autonomous Security Lab');
    await expect(groupCard).toContainText('617');
    await expect(groupCard).toContainText('6 unique papers');

    for (const osName of ['macos', 'windows', 'linux'] as const) {
      for (const theme of ['dark', 'light'] as const) {
        await page.goto(`/?surface=studio&os=${osName}&theme=${theme}`);
        await expect(page.getByTestId('hero-total-citations')).toContainText('1,436');
        await page.screenshot({
          path: `test-results/visual/studio-overview-${osName}-${theme}.png`,
        });
      }
    }
  });

  test('3. Time-Machine history scrubbing across Studio, Menu Bar Popover & Desktop Widget presets', async ({
    page,
  }) => {
    await page.goto('/?surface=studio&os=macos&theme=dark');
    const studioSlider = page.getByTestId('studio-tm-slider');
    await studioSlider.fill('0');
    await expect(page.getByTestId('hero-total-citations')).toContainText('1,428');
    await page.getByRole('button', { name: 'Back to Live' }).click();
    await expect(page.getByTestId('hero-total-citations')).toContainText('1,436');

    // Menu Bar Quick Popover scrubbing & Year Snapshot badge
    await page.setViewportSize({ width: 440, height: 600 });
    await page.goto('/?surface=popover&os=macos&theme=dark');
    await expect(page.getByTestId('popover-total')).toContainText('1,436');
    await expect(page.getByTestId('popover-road-h1')).toContainText('to reach h20');
    await page.screenshot({ path: 'test-results/visual/menubar-popover-macos-dark.png' });

    const popSlider = page.getByLabel('Time machine history slider');
    await popSlider.fill('0');
    await expect(page.getByTestId('popover-total')).toContainText('1,428');
    await expect(page.getByTestId('time-machine-box')).toContainText('Year Snapshot');

    // Desktop Widget Surface & all 3 minimal presets
    await page.setViewportSize({ width: 420, height: 320 });
    await page.goto('/?surface=widget&os=windows&theme=dark');
    await expect(page.getByTestId('widget-card')).toContainText('1,436');
    await page.screenshot({ path: 'test-results/visual/desktop-widget-windows-dark.png' });

    await page.getByRole('button', { name: 'micro pill' }).click();
    await expect(page.getByTestId('widget-micro-pill')).toContainText('1,436');
    await page.getByRole('button', { name: 'lab card' }).click();
    await expect(page.getByTestId('widget-card')).toContainText('★ Agentic Security in Large Language Models');
  });

  test('4. Topic Momentum Treemap & Citation Intelligence search/intent/self-cite accuracy', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1360, height: 860 });
    await page.goto('/?surface=studio&os=macos&theme=dark');

    await page.getByTestId('nav-topics').click();
    await expect(page.getByTestId('topic-treemap')).toBeVisible();
    await expect(page.locator('main')).toContainText('Agentic AI Security');
    await expect(page.locator('main')).toContainText('30d: +6');
    await page.screenshot({ path: 'test-results/visual/studio-topic-momentum-macos-dark.png' });

    await page.getByTestId('nav-intelligence').click();
    await expect(page.getByTestId('intent-breakdown')).toBeVisible();
    await expect(page.locator('main')).toContainText('MIT CSAIL (US)');
    await expect(page.locator('main')).toContainText('ETH Zürich (CH)');
    await expect(page.getByTestId('who-cited-me-card')).toContainText(
      'Provable Guardrails for Autonomous Coding Agents',
    );
    await page.screenshot({ path: 'test-results/visual/studio-citation-intelligence-windows-dark.png' });

    // Interactive search filter on citing works
    const filterInput = page.getByPlaceholder('Filter citing title, author, venue…');
    await filterInput.fill('Bengio');
    await expect(page.getByTestId('who-cited-me-card')).toContainText(
      'Runtime Verification of Multi-Modal Planners',
    );
    await expect(page.getByTestId('who-cited-me-card')).not.toContainText(
      'Composable Capability Isolation in Kernel Sandboxes',
    );
  });

  test('5. All 5 Share Card themes, Retina PNG binary header, Adaptive Cards & LaTeX/Tenure exports', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1360, height: 860 });
    await page.goto('/?surface=studio&os=windows&theme=dark');
    await page.getByTestId('nav-cards').click();

    for (const theme of ['record', 'night', 'gazette', 'certificate', 'glass'] as const) {
      await page.getByTestId(`theme-card-${theme}`).click();
      await expect(page.getByTestId('share-card-svg-preview').locator('svg')).toBeVisible();
      await expect(page.getByTestId('share-card-svg-preview')).toContainText('1,436');
    }
    await page.getByTestId('theme-card-night').click();
    await page.screenshot({ path: 'test-results/visual/studio-share-cards-windows-dark.png' });

    // Verify Retina PNG endpoint returns valid binary PNG header
    const pngRes = await fetch(
      `http://127.0.0.1:${STUDIO_PORT}/api/share-card.png?profile_id=ADA01&theme=night`,
    );
    expect(pngRes.ok).toBeTruthy();
    const pngBuf = Buffer.from(await pngRes.arrayBuffer());
    expect(pngBuf.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]))).toBeTruthy();
    expect(pngBuf.length).toBeGreaterThan(15_000);

    // Switch Windows 11 Adaptive Card v1.6 across small, medium, and large
    for (const sz of ['small', 'medium', 'large'] as const) {
      await page.getByTestId(`adaptive-size-${sz}`).click();
      await expect(page.getByTestId('win11-adaptive-card-preview')).toContainText('1,436');
    }

    await expect(page.getByTestId('latex-macros-pre')).toContainText(
      '\\newcommand{\\TotalCitations}{1,436}',
    );
    await page.locator('details summary').click();
    await expect(page.getByTestId('latex-cv-card')).toContainText('MIT CSAIL');
  });

  test('6. Live Menu Bar format switching, OS autostart file creation & JSON Export/Merge-Import roundtrip', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1360, height: 860 });
    await page.goto('/?surface=studio&os=linux&theme=dark');
    await page.getByTestId('nav-settings').click();

    // Menu bar format transitions
    const fmtSelect = page.getByTestId('menubar-format-select');
    await fmtSelect.selectOption('total_and_h_index');
    await expect(page.getByTestId('menubar-preview-label')).toHaveText('1,436 · h19');
    await fmtSelect.selectOption('delta_only');
    await expect(page.getByTestId('menubar-preview-label')).toHaveText('+8');
    await fmtSelect.selectOption('total_and_delta');
    await expect(page.getByTestId('menubar-preview-label')).toHaveText('1,436 +8');

    // Toggle Launch at Login & assert isolated XDG autostart .desktop file was written!
    await page.getByTestId('launch-at-login-checkbox').click();
    await expect(page.getByTestId('launch-at-login-checkbox')).toBeChecked();
    const desktopFile = path.join(tempDataDir, 'autostart', 'org.citetrack.App.desktop');
    await expect.poll(() => fs.existsSync(desktopFile)).toBeTruthy();
    expect(fs.readFileSync(desktopFile, 'utf8')).toContain('X-GNOME-Autostart-enabled=true');

    // Export full JSON bundle, delete GRACE02 profile, verify removal, then Merge-Import JSON to restore GRACE02!
    const exportedJson = await (await fetch(`http://127.0.0.1:${STUDIO_PORT}/api/export.json`)).text();
    expect(exportedJson).toContain('GRACE02');

    await page.getByTestId('remove-profile-GRACE02').click();
    await expect(page.getByTestId('studio-profile-select').locator('option')).toHaveCount(1);

    const tmpExportFile = path.join(tempDataDir, 'backup.json');
    fs.writeFileSync(tmpExportFile, exportedJson, 'utf8');
    await page.getByTestId('import-json-input').setInputFiles(tmpExportFile);
    await expect(page.getByTestId('studio-profile-select').locator('option')).toHaveCount(2);

    // Switch active profile to Dr. Grace Hopper
    await page.getByTestId('studio-profile-select').selectOption('GRACE02');
    await expect(page.getByTestId('active-author-name')).toHaveText('Dr. Grace Hopper');
    await page.getByTestId('studio-profile-select').selectOption('ADA01');
    await expect(page.getByTestId('active-author-name')).toHaveText('Dr. Ada Lovelace');
  });

  test('7. Google Scholar HTTP 429 / CAPTCHA rate-limit resilience preserves all local data', async ({
    page,
  }) => {
    await fetch(`http://127.0.0.1:${MOCK_PORT}/admin/set-day?day=99`, { method: 'POST' });

    const syncRes = await fetch(`http://127.0.0.1:${STUDIO_PORT}/api/sync`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({}),
    });
    expect(syncRes.ok).toBeTruthy();
    const report = await syncRes.json();
    expect(report.synced_profiles).toBe(0);
    expect(report.warnings.length).toBeGreaterThan(0);

    await page.goto('/?surface=studio&os=macos&theme=dark');
    await expect(page.getByTestId('hero-total-citations')).toContainText('1,436');
    await expect(page.getByTestId('hero-h-index')).toContainText('19');
  });
});
