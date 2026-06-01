import { mount } from 'svelte';
import { getCurrentWindow } from '@tauri-apps/api/window';
import App from './App.svelte';
import Overlay from './Overlay.svelte';
import './app.css';

const target = document.getElementById('app');
if (!target) {
  throw new Error('Mount target #app not found');
}

// Tauri creates both webviews up front. Branching on label keeps the overlay
// route from pulling the dashboard, settings panel, or Threlte into its
// import graph - Vite tree-shakes the unused side of this if/else at build.
// A non-Tauri context (plain `vite preview` in a browser) cannot resolve
// `getCurrentWindow().label`; default to the main App so the dev tooling
// experience does not crash on load.
function currentWindowLabel(): string | null {
  try {
    return getCurrentWindow().label ?? null;
  } catch {
    return null;
  }
}

const label = currentWindowLabel();
const root = label === 'overlay'
  ? mount(Overlay, { target })
  : mount(App, { target });

export default root;
