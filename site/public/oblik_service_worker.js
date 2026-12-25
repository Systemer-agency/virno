// The program used to live at this address and left its service worker in the browsers of its
// users. Browsers look here for a newer one: this one removes itself.
'use strict';

self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', (event) => event.waitUntil(self.registration.unregister()));
