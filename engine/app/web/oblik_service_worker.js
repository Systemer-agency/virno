// The service worker of chekchek: it caches nothing.
//
// It is here only so that the program can be installed: Samsung Internet
// offers the installation only to a page with a registered service worker,
// and Chrome invites to install by itself only when the worker has a
// `fetch` handler (A.1–A.2).
//
// The handler answers nothing (`respondWith` is never called), so the
// browser takes every request to the network exactly as without a worker:
// the files of the client with `Cache-Control: no-cache` of `ledgerd`, the
// calls of `/rpc` and of the other channels of agents, the sign-in of an
// access gate. No Cache Storage: a reload always gets the client of the
// running server. Offline work
// is not a goal: the books need the server.
//
// The handler is not empty on purpose: Chrome skips a worker whose fetch
// handler has no body and then counts it as having none.
'use strict';

self.addEventListener('install', () => {
  // A new worker takes over at once: nothing of the old one is worth waiting for.
  self.skipWaiting();
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    (async () => {
      // A cache left by an older worker of this origin (Flutter's caching
      // `flutter_service_worker.js` of old builds) goes away.
      for (const key of await caches.keys()) await caches.delete(key);
      await self.clients.claim();
    })(),
  );
});

self.addEventListener('fetch', (event) => {
  // To the network, as without a worker.
  return void event;
});
