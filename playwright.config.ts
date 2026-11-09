import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: './e2e',
  outputDir: './test-results/pw-runs',
  timeout: 60_000,
  fullyParallel: false,
  workers: 1,
  retries: 1,
  use: {
    baseURL: 'http://127.0.0.1:18941',
    viewport: { width: 1360, height: 860 },
    deviceScaleFactor: 2,
    trace: 'retain-on-failure',
  },
});
