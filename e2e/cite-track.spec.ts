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

    const exeName = process.platform === 'win32' ? 'citetrack.exe' : 'citetrack';
    const binPath = process.env.CITETRACK_BIN
      ? path.resolve(process.env.CITETRACK_BIN)
      : path.resolve('target/debug', exeName);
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
          CITETRACK_AUTOSTART_DIR: path.join(tempDataDir, 'autostart'),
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
    const shutdown = (proc: ChildProcess | null) =>
      new Promise<void>((resolve) => {
        if (!proc || proc.exitCode !== null || proc.signalCode !== null) {
          resolve();
          return;
        }
        const killTimer = setTimeout(() => proc.kill('SIGKILL'), 5_000);
        proc.once('exit', () => {
          clearTimeout(killTimer);
          resolve();
        });
        proc.kill('SIGTERM');
      });
    await shutdown(mockProc);
    await shutdown(studioProc);
    if (tempDataDir) {
      fs.rmSync(tempDataDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 150 });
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
    const groupFormCard = page.getByTestId('create-group-card');
    const checkboxFor = (name: string) =>
      groupFormCard.locator('label', { hasText: name }).locator('input[type="checkbox"]');
    await checkboxFor('Dr. Ada Lovelace').check();
    await checkboxFor('Dr. Grace Hopper').check();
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

    // Each theme renders a distinct eyebrow/banner string in the server SVG.
    // Assert on the freshly fetched SVG body (not the possibly-stale preview)
    // and on the <img> preview loading after each theme switch.
    const themeEyebrow: Record<string, string> = {
      record: 'CITATION RECORD',
      night: 'ACADEMIC IMPACT',
      gazette: 'SCHOLARLY GAZETTE DISPATCH',
      certificate: 'VERIFIED CITATION MILESTONE',
      glass: 'CITETRACK · LIVE SNAPSHOT',
    };
    for (const theme of ['record', 'night', 'gazette', 'certificate', 'glass'] as const) {
      const svgResponse = page.waitForResponse(
        (res) =>
          res.url().includes(`/api/share-card.svg?`) &&
          res.url().includes(`theme=${theme}`) &&
          res.status() === 200,
      );
      await page.getByTestId(`theme-card-${theme}`).click();
      const svgBody = await (await svgResponse).text();
      expect(svgBody).toContain(themeEyebrow[theme]);
      expect(svgBody).toContain('1,436');
      await expect(page.getByTestId('share-card-svg-preview').locator('img')).toBeVisible();
      await expect(page.getByTestId('share-card-svg-preview').locator('img')).toHaveAttribute(
        'src',
        /^blob:/,
      );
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
    // Today-delta semantics: no snapshot captured "today" (mock dates are
    // historical), so the delta renders 0 and the total renders plain.
    await expect(page.getByTestId('menubar-preview-label')).toHaveText('0');
    await fmtSelect.selectOption('total_and_delta');
    await expect(page.getByTestId('menubar-preview-label')).toHaveText('1,436');

    // Toggle Launch at Login & assert the OS-native autostart entry was written!
    // CITETRACK_AUTOSTART_DIR isolates autostart manifests inside tempDataDir so
    // Linux, macOS, and Windows (x64 & ARM64) never mutate real host login items.
    await page.getByTestId('launch-at-login-checkbox').click();
    await expect(page.getByTestId('launch-at-login-checkbox')).toBeChecked();
    const hostOs = (await (await fetch(`http://127.0.0.1:${STUDIO_PORT}/api/host-platform`)).json())
      .os as string;
    const autostartDir = path.join(tempDataDir, 'autostart');
    let autostartFile = '';
    if (hostOs === 'linux') {
      autostartFile = path.join(autostartDir, 'org.citetrack.App.desktop');
      await expect.poll(() => fs.existsSync(autostartFile)).toBeTruthy();
      expect(fs.readFileSync(autostartFile, 'utf8')).toContain('X-GNOME-Autostart-enabled=true');
    } else if (hostOs === 'macos') {
      autostartFile = path.join(autostartDir, 'org.citetrack.app.plist');
      await expect.poll(() => fs.existsSync(autostartFile)).toBeTruthy();
      expect(fs.readFileSync(autostartFile, 'utf8')).toContain('<key>RunAtLoad</key>');
    } else if (hostOs === 'windows') {
      autostartFile = path.join(autostartDir, 'CiteTrack.run.json');
      await expect.poll(() => fs.existsSync(autostartFile)).toBeTruthy();
      const regPayload = JSON.parse(fs.readFileSync(autostartFile, 'utf8')) as {
        key: string;
        name: string;
        command: string;
      };
      expect(regPayload.name).toBe('CiteTrack');
      expect(regPayload.command).toContain('--background');
    }
    if (autostartFile) {
      await page.getByTestId('launch-at-login-checkbox').click();
      await expect(page.getByTestId('launch-at-login-checkbox')).not.toBeChecked();
      await expect.poll(() => !fs.existsSync(autostartFile)).toBeTruthy();
    }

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

    // Verify About CiteTrack card in Settings & About modal with author contact info
    await expect(page.getByTestId('about-author-card')).toContainText('Rabimba Karanjai');
    await expect(page.getByTestId('about-author-card')).toContainText('https://rabimba.github.io');

    await page.getByTestId('open-about-btn').click();
    await expect(page.getByTestId('about-modal')).toBeVisible();
    await expect(page.getByTestId('about-author-name')).toHaveText('Rabimba Karanjai');
    await expect(page.getByTestId('about-author-website')).toContainText(
      'https://rabimba.github.io',
    );
    await page.getByTestId('close-about-btn').click();
    await expect(page.getByTestId('about-modal')).toHaveCount(0);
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

  test('8. Time-machine out-of-order responses never show stale snapshot data', async ({
    page,
  }) => {
    await fetch(`http://127.0.0.1:${MOCK_PORT}/admin/set-day?day=2`, { method: 'POST' });

    await page.setViewportSize({ width: 1360, height: 860 });
    await page.goto('/?surface=studio&os=linux&theme=dark');

    // Drag rapidly across several historical points; whichever scrub response
    // lands last must match the slider's current position (monotonic guard).
    const slider = page.getByTestId('studio-tm-slider');
    await slider.focus();
    for (const pos of ['0', '1', '2', '1', '0', '1']) {
      await slider.fill(pos);
    }
    // Position 1 is a fixed historical point; final UI state must match it.
    const tmCard = page.getByTestId('studio-time-machine');
    await expect(tmCard).toContainText('Viewing', { timeout: 10_000 });
    await expect(page.getByTestId('hero-total-citations')).not.toContainText('1,436');

    // Back to live: state clears locally (no network fetch); a late
    // out-of-order scrub response must not resurrect stale data.
    await page.getByRole('button', { name: 'Back to Live' }).click();
    await expect(page.getByTestId('hero-total-citations')).toContainText('1,436');
  });

  test('9. QuickPopover profile switch resets time-machine view to live data', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 440, height: 600 });
    await page.goto('/?surface=popover&os=linux&theme=dark');

    // Scrub to a historical snapshot for the current profile.
    await page.getByLabel('Time machine history slider').fill('0');
    await expect(page.getByTestId('popover-total')).toContainText('1,428');

    // Switching profiles must drop the historical view instead of showing
    // the previous profile's snapshot.
    await page.getByLabel('Select profile').selectOption('GRACE02');
    await expect(page.getByTestId('popover-total')).not.toContainText('1,428');
    await expect(page.getByTestId('time-machine-box')).not.toContainText('Year Snapshot');

    // And back — still live view.
    await page.getByLabel('Select profile').selectOption('ADA01');
    await expect(page.getByTestId('popover-total')).toContainText('1,436');
  });

  test('10. Import file input reset allows re-importing the same file & lab group delta renders sign', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1360, height: 860 });
    await page.goto('/?surface=studio&os=linux&theme=dark');
    await page.getByTestId('nav-settings').click();

    // Export, then import the SAME file twice — only possible if the input
    // value is reset after handling (second import of same file re-fires change).
    const bundleFile = path.join(tempDataDir, 'double-import.json');
    const exported = await (
      await fetch(`http://127.0.0.1:${STUDIO_PORT}/api/export.json`)
    ).text();
    fs.writeFileSync(bundleFile, exported, 'utf8');

    const input = page.getByTestId('import-json-input');
    await input.setInputFiles(bundleFile);
    await expect(page.getByTestId('studio-profile-select').locator('option')).toHaveCount(2);
    await input.setInputFiles(bundleFile);
    await expect(page.getByTestId('studio-profile-select').locator('option')).toHaveCount(2);
    await expect(page.getByTestId('action-error')).toHaveCount(0);

    // Lab group delta pill must render a signed value (no "+-N").
    await page.getByTestId('nav-overview').click();
    const groupCard = page.getByTestId('lab-groups-overview');
    await expect(groupCard).toContainText('Autonomous Security Lab');
    const pillText = await groupCard.locator('.delta-pill').first().textContent();
    expect(pillText).not.toMatch(/^\+-/);
  });
});
