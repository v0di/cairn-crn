import { defineConfig } from '@playwright/test';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
const appRoot = path.dirname(fileURLToPath(import.meta.url)),
  workspace = path.dirname(appRoot);
process.chdir(workspace);
export default defineConfig({
  testDir: './e2e',
  workers: 1,
  timeout: 90000,
  reporter: [
    ['list'],
    ['json', { outputFile: path.join(workspace, 'evidence/apps/ui-results.json') }],
  ],
  use: { headless: true, trace: 'retain-on-failure', screenshot: 'only-on-failure' },
  outputDir: 'test-results',
});
