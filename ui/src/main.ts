import { mount } from 'svelte';
import './app.css';
import App from './App.svelte';
import MonitorWindow from './components/MonitorWindow.svelte';
import { client } from './lib/app.svelte';
import { initCore } from './lib/core';
import { isMonitorWindow } from './lib/desktop';

// The same page is the whole UI, or only the monitor when the desktop app
// opens it in a window of its own.
const root = isMonitorWindow(location.pathname) ? MonitorWindow : App;

// The core's WebAssembly functions must be ready before the first render.
initCore()
  .then(() => {
    client.connect();
    const target = document.getElementById('app');
    if (!target) throw new Error('missing #app');
    mount(root, { target });
  })
  .catch((e: unknown) => {
    document.body.textContent = `KLight could not start: ${String(e)}`;
  });
