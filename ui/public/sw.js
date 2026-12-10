// The phone app's service worker (docs/specs/companion.md, sections 5 and 6):
// notifications, and the app's own files kept for when the computer is off.
// A push holds a kind and an opaque id, never what an agent does, so the text
// is fixed here. Only the app's static files are kept, never an answer from
// /api or the socket: with the computer off the app still opens and says so.

const TEXT = {
  approval: "An agent needs your approval.",
  review: "An agent's work is ready for your review.",
  failed: "An agent stopped with an error.",
  question: "An agent has a question for you.",
};

const SHELL = "ovra-shell-1";
/** How long a page load waits for the computer before the kept copy opens. */
const WAIT_MS = 3000;

self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (event) => event.waitUntil(self.clients.claim()));

/** The app's static files: the page, its scripts and styles, icons, manifest. */
function kept(url) {
  if (url.origin !== self.location.origin) return false;
  const path = url.pathname;
  return (
    path === "/" ||
    path === "/mobile.html" ||
    path.startsWith("/assets/") ||
    /^\/[\w.-]+\.(png|webmanifest)$/.test(path)
  );
}

/** Keeps the page and drops files the new page no longer names. */
async function keepPage(response) {
  const cache = await caches.open(SHELL);
  const text = await response.clone().text();
  await cache.put("/", response);
  for (const request of await cache.keys()) {
    const path = new URL(request.url).pathname;
    if (path.startsWith("/assets/") && !text.includes(path)) await cache.delete(request);
  }
}

async function page(event) {
  const network = fetch(event.request).then((response) => {
    if (response.ok) event.waitUntil(keepPage(response.clone()));
    return response;
  });
  const late = new Promise((resolve) => setTimeout(resolve, WAIT_MS));
  const first = await Promise.race([network.catch(() => null), late]);
  if (first) return first;
  const copy = await caches.match("/");
  return copy ?? network;
}

async function file(event) {
  try {
    const response = await fetch(event.request);
    if (response.ok) {
      const copy = response.clone();
      event.waitUntil(caches.open(SHELL).then((cache) => cache.put(event.request, copy)));
    }
    return response;
  } catch (error) {
    const copy = await caches.match(event.request);
    if (copy) return copy;
    throw error;
  }
}

self.addEventListener("fetch", (event) => {
  const url = new URL(event.request.url);
  if (event.request.method !== "GET" || !kept(url)) return;
  event.respondWith(event.request.mode === "navigate" ? page(event) : file(event));
});

self.addEventListener("push", (event) => {
  let kind = "approval";
  try {
    const data = event.data?.json();
    if (data && typeof data.kind === "string" && Object.hasOwn(TEXT, data.kind)) kind = data.kind;
  } catch {
    // Not JSON: still say that something waits.
  }
  event.waitUntil(
    self.registration.showNotification("Ovra", {
      body: TEXT[kind],
      tag: kind,
      icon: "/phone-icon-256.png",
    }),
  );
});

self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  event.waitUntil(
    self.clients.matchAll({ type: "window", includeUncontrolled: true }).then((windows) => {
      const open = windows.find((w) => new URL(w.url).origin === self.location.origin);
      return open ? open.focus() : self.clients.openWindow("/#/");
    }),
  );
});
