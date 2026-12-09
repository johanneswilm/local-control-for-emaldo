// Emaldo Power Core PWA service worker.
// Network-first for API/stream (live data must be fresh); cache-first for the
// app shell so it opens when the network blips.
const CACHE = 'emaldo-shell-v2';
const SHELL = ['/', '/manifest.webmanifest', '/icon.svg'];

self.addEventListener('install', (e) => {
  e.waitUntil(caches.open(CACHE).then((c) => c.addAll(SHELL)).catch(() => {}));
  self.skipWaiting();
});

self.addEventListener('activate', (e) => {
  e.waitUntil(caches.keys().then((keys) =>
    Promise.all(keys.filter((k) => k !== CACHE).map((k) => caches.delete(k)))));
  self.clients.claim();
});

self.addEventListener('fetch', (e) => {
  const url = new URL(e.request.url);
  if (url.pathname.startsWith('/api/')) return; // never cache live data
  if (e.request.method !== 'GET') return;
  // Network-first so a driver update is picked up immediately; fall back to
  // the cached shell only when offline. A tab URL (/plan/ ...) is the same
  // shell, so an offline navigation falls back to the cached root page.
  e.respondWith(
    fetch(e.request).then((r) => {
      const copy = r.clone();
      caches.open(CACHE).then((c) => c.put(e.request, copy)).catch(() => {});
      return r;
    }).catch(() => e.request.mode === 'navigate'
      ? caches.match('/')
      : caches.match(e.request))
  );
});