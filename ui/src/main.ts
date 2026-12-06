import { mount } from 'svelte';
import './app.css';
import App from './App.svelte';
import MonitorWindow from './components/MonitorWindow.svelte';
import { client } from './lib/app.svelte';
import { initCore } from './lib/core';
import { isMonitorWindow, startupMark } from './lib/desktop';
import { trackStartup } from './lib/startupMarks';

startupMark('script running');

// The same page is the whole UI, or only the monitor when the desktop app
// opens it in a window of its own.
const root = isMonitorWindow(location.pathname) ? MonitorWindow : App;

// The core's WebAssembly functions must be ready before the first render.
initCore()
  .then(() => {
    startupMark('core ready');
    trackStartup((f) => client.subscribe(f), startupMark, (f) => requestAnimationFrame(() => f()));
    client.connect();
    const target = document.getElementById('app');
    if (!target) throw new Error('missing #app');
    mount(root, { target });
    startupMark('mounted');
    requestAnimationFrame(() => requestAnimationFrame(() => startupMark('first frame')));
  })
  .catch((e: unknown) => {
    startupMark(`could not start: ${String(e)}`);
    document.body.textContent = `KLight could not start: ${String(e)}`;
  });
