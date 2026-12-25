import { defineConfig, type HeadConfig } from 'vitepress';

const SITE = 'https://kernel-machine.github.io/KLight/';
const DESCRIPTION =
  'Free, open source DMX lighting control software for Windows, macOS and Linux: ' +
  'virtual console, scenes, chasers, cue lists, effects and a 3D stage view.';

/** What search engines show about the program itself; on the home page only. */
const SOFTWARE = {
  '@context': 'https://schema.org',
  '@type': 'SoftwareApplication',
  name: 'KLight',
  description: DESCRIPTION,
  url: SITE,
  image: `${SITE}social.png`,
  applicationCategory: 'MultimediaApplication',
  operatingSystem: 'Windows, macOS, Linux',
  license: 'https://www.gnu.org/licenses/gpl-3.0.html',
  downloadUrl: 'https://github.com/kernel-machine/KLight/releases',
  sameAs: 'https://github.com/kernel-machine/KLight',
  offers: { '@type': 'Offer', price: 0, priceCurrency: 'EUR' },
};

// The user documentation of KLight, published on GitHub Pages:
//   cd docs && npm ci && npm run dev     (local preview)
// The sections follow Diátaxis: tutorials (learn by doing), how-to guides (one
// task each), reference (exact descriptions) and concepts (the why).
// Images under images/shots are generated: `cd ui && npm run docs:shots`.
// reference/_generated/*.md are written by crates/klight-sim/tests/docs_reference.rs
// (KLIGHT_UPDATE_GOLDEN=1) and included in the reference pages.
// Every page has a `description` in its frontmatter, shown by search engines,
// and a `title` when its heading alone does not say what the page is about.
export default defineConfig({
  title: 'KLight',
  description: DESCRIPTION,
  lang: 'en-US',
  base: '/KLight/',
  cleanUrls: true,
  lastUpdated: true,
  sitemap: { hostname: SITE },
  // Not pages of the site: the guide for contributors of controller profiles
  // (linked from GitHub) and the demo show of the screenshots.
  srcExclude: ['controller-profiles.md', 'demo/**', 'README.md', '**/_generated/**'],
  head: [
    ['link', { rel: 'icon', href: '/KLight/icon.svg' }],
    // Proves to Google Search Console who owns the site: keep it.
    ['meta', { name: 'google-site-verification', content: 'tp7cQoqX7bjxXZTGkh3kz5cFtwLtEamKFRse7t7ThUM' }],
  ],
  // The address of each page (it also answers with .html) and its link preview.
  transformHead({ page, title, description }) {
    if (page === '404.md') return [];
    const url = SITE + page.replace(/(^|\/)index\.md$/, '$1').replace(/\.md$/, '');
    const head: HeadConfig[] = [
      ['link', { rel: 'canonical', href: url }],
      ['meta', { property: 'og:type', content: 'website' }],
      ['meta', { property: 'og:site_name', content: 'KLight' }],
      ['meta', { property: 'og:url', content: url }],
      ['meta', { property: 'og:title', content: title }],
      ['meta', { property: 'og:description', content: description }],
      ['meta', { property: 'og:image', content: `${SITE}social.png` }],
      ['meta', { property: 'og:image:width', content: '1200' }],
      ['meta', { property: 'og:image:height', content: '630' }],
      ['meta', { property: 'og:image:alt', content: 'KLight: DMX lighting control for live shows' }],
      ['meta', { name: 'twitter:card', content: 'summary_large_image' }],
    ];
    if (page === 'index.md') {
      head.push(['script', { type: 'application/ld+json' }, JSON.stringify(SOFTWARE)]);
    }
    return head;
  },
  themeConfig: {
    logo: { light: '/logo-light.svg', dark: '/logo-dark.svg', alt: 'KLight' },
    siteTitle: false,
    nav: [
      { text: 'Tutorials', link: '/tutorials/first-show', activeMatch: '/tutorials/' },
      { text: 'How-to guides', link: '/how-to/programming/cue-lists', activeMatch: '/how-to/' },
      { text: 'Reference', link: '/reference/screens/fixtures', activeMatch: '/reference/' },
      { text: 'Concepts', link: '/concepts/intentions', activeMatch: '/concepts/' },
      { text: 'Download', link: 'https://github.com/kernel-machine/KLight/releases/latest' },
    ],
    sidebar: [
      {
        text: 'Getting started',
        items: [
          { text: 'What is KLight', link: '/' },
          { text: 'Install', link: '/install' },
        ],
      },
      {
        text: 'Tutorials',
        items: [
          { text: 'Your first show', link: '/tutorials/first-show' },
          { text: 'A theatre show', link: '/tutorials/theatre-cue-list' },
          { text: 'Playing live', link: '/tutorials/playing-live' },
        ],
      },
      {
        text: 'How-to guides',
        items: [
          {
            text: 'Patch & fixtures',
            collapsed: true,
            items: [
              { text: 'Add fixtures from the library', link: '/how-to/patch/add-fixtures' },
              { text: 'Rearrange the patch', link: '/how-to/patch/patch-grid' },
              { text: 'Make a fixture definition', link: '/how-to/patch/fixture-editor' },
              { text: 'Use your own fixture folder', link: '/how-to/patch/user-fixture-folder' },
            ],
          },
          {
            text: 'Programming',
            collapsed: false,
            items: [
              { text: 'Scenes', link: '/how-to/programming/scenes' },
              { text: 'Chasers', link: '/how-to/programming/chasers' },
              { text: 'Cue lists', link: '/how-to/programming/cue-lists' },
              { text: 'Movement effects', link: '/how-to/programming/movements' },
              { text: 'Matrix effects', link: '/how-to/programming/matrix' },
              { text: 'Palettes', link: '/how-to/programming/palettes' },
              { text: 'Fit movements to the venue', link: '/how-to/programming/areas' },
            ],
          },
          {
            text: 'Live',
            collapsed: true,
            items: [
              { text: 'Build a virtual console', link: '/how-to/live/virtual-console' },
              { text: 'Faders and fader banks', link: '/how-to/live/faders' },
              { text: 'Switch between chasers', link: '/how-to/live/switch-chasers' },
              { text: 'Change the show during a show', link: '/how-to/live/sandbox' },
              { text: 'Quick control with the Simple Desk', link: '/how-to/live/simple-desk' },
            ],
          },
          {
            text: 'Tempo & sync',
            collapsed: true,
            items: [
              { text: 'Tap the tempo', link: '/how-to/tempo/tap' },
              { text: 'Follow Ableton Link', link: '/how-to/tempo/ableton-link' },
              { text: 'Follow VirtualDJ (OS2L)', link: '/how-to/tempo/os2l' },
            ],
          },
          {
            text: 'Hardware',
            collapsed: true,
            items: [
              { text: 'Connect a DMX interface', link: '/how-to/hardware/dmx-interfaces' },
              { text: 'Use a MIDI controller', link: '/how-to/hardware/midi-controllers' },
              { text: 'Write a controller profile', link: '/how-to/hardware/controller-profiles' },
            ],
          },
          {
            text: 'Show files',
            collapsed: true,
            items: [
              { text: 'Save and open shows', link: '/how-to/show/saving' },
              { text: 'Recover from a backup', link: '/how-to/show/backups' },
              { text: 'Undo and redo', link: '/how-to/show/undo' },
              { text: 'Report a crash', link: '/how-to/show/report-a-crash' },
            ],
          },
        ],
      },
      {
        text: 'Reference',
        items: [
          {
            text: 'Screens',
            collapsed: true,
            items: [
              { text: 'Fixtures', link: '/reference/screens/fixtures' },
              { text: 'FX', link: '/reference/screens/fx' },
              { text: 'Virtual Console', link: '/reference/screens/virtual-console' },
              { text: 'Simple Desk', link: '/reference/screens/simple-desk' },
              { text: 'Devices', link: '/reference/screens/devices' },
              { text: 'Settings', link: '/reference/screens/settings' },
              { text: 'Stage', link: '/reference/screens/stage' },
              { text: 'Status bar and DMX monitor', link: '/reference/screens/status-bar' },
            ],
          },
          { text: 'Keyboard shortcuts', link: '/reference/keyboard' },
          { text: 'Settings', link: '/reference/settings' },
          { text: 'Effect parameters', link: '/reference/effects' },
          { text: 'Controller profile format', link: '/reference/controller-profile-format' },
          { text: 'OS2L messages', link: '/reference/os2l' },
          { text: 'Show file format', link: '/reference/show-file' },
          { text: 'Limits', link: '/reference/limits' },
        ],
      },
      {
        text: 'Concepts',
        items: [
          { text: 'Intentions, not channels', link: '/concepts/intentions' },
          { text: 'How looks combine', link: '/concepts/priorities' },
          { text: 'Tempo, beats and bars', link: '/concepts/tempo' },
          { text: 'The sandbox', link: '/concepts/sandbox' },
          { text: 'Built to never go dark', link: '/concepts/safety' },
        ],
      },
    ],
    socialLinks: [{ icon: 'github', link: 'https://github.com/kernel-machine/KLight' }],
    editLink: {
      pattern: 'https://github.com/kernel-machine/KLight/edit/main/docs/:path',
      text: 'Edit this page on GitHub',
    },
    search: { provider: 'local' },
    footer: {
      message: 'Free software under the GNU General Public License, version 3 or later.',
    },
    outline: 'deep',
  },
});
