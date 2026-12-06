import { defineConfig } from '@playwright/test';

// Main-flow tests against a real engine serving the built UI:
//   cargo build -p klight-engine && npm run build && npm run e2e
// Uses the system Chrome when PW_CHANNEL=chrome (no browser download needed).
//
// Every spec file drives its own engine (its own port and show file): the
// files run in parallel, and the tests of a file build on what the earlier
// ones patched, so they must never see each other's show.
const engines = [
  { name: 'main', spec: 'main.spec.ts', port: 9411 },
  { name: 'stage', spec: 'stage.spec.ts', port: 9412 },
  { name: 'sandbox', spec: 'sandbox.spec.ts', port: 9413 },
  { name: 'layout', spec: 'layout.spec.ts', port: 9414 },
  { name: 'patch', spec: 'patch.spec.ts', port: 9415 },
  { name: 'console', spec: 'console.spec.ts', port: 9416 },
];

export default defineConfig({
  testDir: 'e2e',
  timeout: 30_000,
  use: {
    channel: process.env.PW_CHANNEL || undefined,
    // Kept only for a failure, to see where a flaky test went wrong on CI.
    trace: 'retain-on-failure',
  },
  projects: engines.map((e) => ({
    name: e.name,
    testMatch: e.spec,
    use: { baseURL: `http://127.0.0.1:${e.port}` },
  })),
  webServer: engines.map((e) => ({
    command: `cd .. && rm -rf target/e2e/${e.name} && mkdir -p target/e2e/${e.name} && ./target/debug/klight-engine --show target/e2e/${e.name}/show.json --bind 127.0.0.1:${e.port} --ui ui/dist --fixtures fixtures`,
    url: `http://127.0.0.1:${e.port}/api/health`,
    reuseExistingServer: false,
  })),
});
