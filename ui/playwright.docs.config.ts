import { defineConfig } from '@playwright/test';

// The screenshots of the user documentation (docs/images), taken from the
// real app against a real engine:
//   cargo build -p klight-engine && npm run build && npm run docs:shots
//
// The engine starts on a copy of the demo show (docs/demo/show.klight.json),
// so every shot shows the same fixtures, groups and cues. `npm run docs:demo`
// builds that show again from an empty one, through the UI.
const port = 9420;
const buildDemo = process.env.KLIGHT_DOCS_DEMO === '1';
// The engine runs inside its folder, so the status bar shows a short path.
const dir = 'target/docs-shots';
const show = buildDemo
  ? `rm -rf ${dir} && mkdir -p ${dir} docs/demo`
  : `rm -rf ${dir} && mkdir -p ${dir} docs/images/shots && cp docs/demo/show.klight.json ${dir}/demo.klight.json`;
const engine = [
  // Backups and runtime state stay here, not beside docs/demo when it is saved.
  '../debug/klight-engine --show demo.klight.json --state-dir state',
  `--bind 127.0.0.1:${port} --ui ../../ui/dist --fixtures ../../fixtures`,
  '--profiles ../../profiles/controllers',
].join(' ');

export default defineConfig({
  testDir: 'docs-shots',
  testMatch: buildDemo ? 'demo.build.ts' : '*.shots.ts',
  // The shots of a page build on each other, and all share one engine.
  workers: 1,
  fullyParallel: false,
  timeout: 60_000,
  use: {
    baseURL: `http://127.0.0.1:${port}`,
    channel: process.env.PW_CHANNEL || undefined,
    viewport: { width: 1440, height: 900 },
    deviceScaleFactor: 2,
    colorScheme: 'dark',
    trace: 'retain-on-failure',
    // A shot whose element is gone fails fast, naming it.
    actionTimeout: 5000,
  },
  webServer: {
    command: `cd .. && ${show} && cd ${dir} && ${engine}`,
    url: `http://127.0.0.1:${port}/api/health`,
    reuseExistingServer: false,
  },
});
