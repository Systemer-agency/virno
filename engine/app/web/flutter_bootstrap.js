{{flutter_js}}
{{flutter_build_config}}

// Installation as an app.
//
// The service worker `oblik_service_worker.js` caches nothing: it lets
// Samsung Internet install the program and Chrome invite to install it.
// `ledgerd` serves every file with `Cache-Control: no-cache` and the worker
// never answers a request itself, so a reload always gets the client of the
// running server. Registering
// it at the root replaces the self-removing `flutter_service_worker.js` the
// build still writes, and any caching worker an older build left.
//
// `beforeinstallprompt` (Chrome, Edge, Samsung Internet) may come before
// the client starts: it is kept in `window.oblikPwa.installPrompt` for the
// item «Встановити застосунок» (`core/ui/pwa/`). The browser's own
// invitation is not suppressed.
(() => {
  const pwa = (window.oblikPwa = { installPrompt: null, installed: false });
  window.addEventListener('beforeinstallprompt', (event) => {
    pwa.installPrompt = event;
  });
  window.addEventListener('appinstalled', () => {
    pwa.installPrompt = null;
    pwa.installed = true;
  });
  if ('serviceWorker' in navigator && window.isSecureContext) {
    navigator.serviceWorker
      .register('oblik_service_worker.js')
      .catch((error) => console.warn('Service worker:', error));
  }
})();

// skwasm renders in one thread. Multi-threaded skwasm (Flutter 3.47.7, a
// cross-origin isolated page) corrupts its memory: after a few
// openings of a document form and Esc the tab froze mid-transition with
// the main thread spinning in `paragraph_layout`, or trapped with
// «memory access out of bounds» / «null function» and stopped handling
// clicks. Single-threaded skwasm passed the same runs without a failure.
_flutter.loader.load({
  config: { forceSingleThreadedSkwasm: true },
});
