<script lang="ts">
// The phone app: pairs once, then connects with its key and shows the
// screen the URL's hash names.
import { onDestroy } from "svelte";
import { waitingTasks } from "../needs/queue";
import Ask from "./Ask.svelte";
import { loadSeen, saveSeen, seenNow } from "./away";
import Computer from "./Computer.svelte";
import Coordinator from "./Coordinator.svelte";
import Home from "./Home.svelte";
import type { Identity, IdentityStore } from "./identity";
import { arrive } from "./nav";
import Offline from "./Offline.svelte";
import Pair from "./Pair.svelte";
import { leaveForHomeScreen, pairLink, pairSecret, takeFromSafari } from "./pair";
import { Phone } from "./phone.svelte";
import { homeScreen as browserHomeScreen, takeBackNotifications } from "./push";
import Review from "./Review.svelte";
import { parseRoute, tabOf } from "./route";
import { connectPhone, type RawSocket, socketUrl, watchLink } from "./socket";
import TabBar from "./TabBar.svelte";
import Task from "./Task.svelte";
import Tasks from "./Tasks.svelte";
import { phoneNeeds, phoneTasks } from "./tasks";

let {
  store,
  origin,
  openSocket = (url: string) => new WebSocket(url),
  post = fetch,
  homeScreen = browserHomeScreen(),
}: {
  store: IdentityStore;
  origin: string;
  openSocket?: (url: string) => RawSocket;
  post?: typeof fetch;
  homeScreen?: { standalone: boolean; appleMobile: boolean };
} = $props();

let pasted = $state("");
let pasteError = $state<string | null>(null);

function pairFromLink(event: SubmitEvent): void {
  event.preventDefault();
  const next = pairLink(pasted, origin);
  if ("problem" in next) {
    pasteError = next.problem;
    return;
  }
  pasteError = null;
  secret = next.secret;
  pasted = "";
}

let hash = $state(location.hash);
let depth: number | null = null;
const onHash = () => {
  hash = location.hash;
  depth = arrive(history, depth);
};
window.addEventListener("hashchange", onHash);
onDestroy(() => window.removeEventListener("hashchange", onHash));

/** `loading` until the store answers; `none`: not paired; `gone`: the computer forgot this phone. */
let identity = $state<Identity | null | "loading" | "gone">("loading");
let phone = $state<Phone | null>(null);
// Read once: the secret leaves the address bar before anything else runs,
// and is dropped once used. Safari on an iPhone leaves it on the computer,
// and the Home Screen app on the same phone takes it from there.
// svelte-ignore state_referenced_locally
const iphoneSafari = homeScreen.appleMobile && !homeScreen.standalone;
const found = pairSecret(location.hash);
let secret = $state(found);
if (found) history.replaceState(null, "", `${location.pathname}#/`);
// svelte-ignore state_referenced_locally
if (found && iphoneSafari) void leaveForHomeScreen(origin, found, post);
depth = arrive(history, depth);

// The store does not change while the app runs.
// svelte-ignore state_referenced_locally
store
  .load()
  .then(
    (kept) => (kept && kept.origin === origin ? kept : null),
    () => null,
  )
  .then(async (kept) => {
    // A key signs for the origin it was paired with only.
    if (!kept && !secret && homeScreen.standalone) secret = await takeFromSafari(origin, post);
    identity = kept;
  });

$effect(() => {
  if (typeof identity !== "object" || identity === null || phone) return;
  const id = identity;
  phone = new Phone(
    connectPhone(
      id,
      () => openSocket(socketUrl(id.origin)),
      () => void forgotten(),
    ),
  );
});

// The phone's socket can die without a word when the phone sleeps or
// changes network: it is checked whenever the app comes back to the screen.
$effect(() => {
  const current = phone;
  if (!current) return;
  return watchLink(
    { check: () => current.retry() },
    {
      addEventListener: (type, listener) =>
        (type === "visibilitychange" ? document : window).addEventListener(type, listener),
      removeEventListener: (type, listener) =>
        (type === "visibilitychange" ? document : window).removeEventListener(type, listener),
      visible: () => document.visibilityState === "visible",
    },
  );
});

async function forgotten(): Promise<void> {
  await store.clear().catch(() => {});
  phone = null;
  identity = "gone";
}

async function paired(next: Identity): Promise<void> {
  await store.save(next);
  secret = null;
  identity = next;
}

const route = $derived(parseRoute(hash));
const tab = $derived(tabOf(route));

/** The app on screen shows what waits: every notification goes. */
function takeBack(): void {
  void navigator.serviceWorker?.getRegistration().then(takeBackNotifications, () => {});
}

/** What was ready or over when the app was last put away, for "Since you left". */
let seen = $state(loadSeen());
/** When the app last came back to the screen: the end of the break the Coordinator's away block sums up. */
let back = $state(Date.now());
$effect(() => {
  const current = phone;
  if (!current) return;
  const hide = () => {
    if (document.visibilityState !== "hidden") {
      back = Date.now();
      takeBack();
      return;
    }
    if (!current.loaded) return;
    seen = seenNow(phoneTasks(current), Date.now());
    saveSeen(seen);
  };
  // Opened from a notification or the Home Screen: no visibilitychange.
  takeBack();
  document.addEventListener("visibilitychange", hide);
  return () => document.removeEventListener("visibilitychange", hide);
});

// The app fills what the keyboard leaves of the screen: the reply box stays
// above it, and the page itself never scrolls (each screen scrolls its body).
$effect(() => {
  const view = window.visualViewport;
  if (!view) return;
  const root = document.documentElement;
  const resize = () => {
    root.style.setProperty("--vvh", `${view.height}px`);
    root.style.setProperty("--vvtop", `${view.offsetTop}px`);
  };
  resize();
  view.addEventListener("resize", resize);
  view.addEventListener("scroll", resize);
  return () => {
    view.removeEventListener("resize", resize);
    view.removeEventListener("scroll", resize);
  };
});
</script>

<main>
  {#if identity === "loading"}
    <p class="center" role="status">Loading…</p>
  {:else if secret && (identity === null || identity === "gone")}
    <div class="page"><Pair
      {origin}
      {secret}
      {post}
      onPaired={paired}
      homeScreenFirst={iphoneSafari}
    /></div>
  {:else if identity === null || identity === "gone"}
    <section class="page center" aria-labelledby="unpaired">
      <h1 id="unpaired">{identity === "gone" ? "This phone is no longer paired" : "Pair this phone first"}</h1>
      <p>On your computer, open Settings, then Phone, and choose Add a phone. Scan the code with this phone's camera.</p>
      {#if homeScreen.standalone && homeScreen.appleMobile}
        <form class="paste" onsubmit={pairFromLink}>
          <label for="pair-link">Or paste the code's link</label>
          <input id="pair-link" type="url" bind:value={pasted} autocomplete="off" placeholder="https://" />
          <button type="submit" class="btn primary">Pair</button>
          {#if pasteError}<p role="alert">{pasteError}</p>{/if}
        </form>
      {/if}
    </section>
  {:else if phone && phone.unreachable && !phone.loaded}
    <Offline retry={() => phone?.retry()} />
  {:else if phone}
    {#if route.screen === "task"}
      <Task {phone} session={route.session} />
    {:else if route.screen === "ask"}
      <Ask {phone} request={route.request} />
    {:else if route.screen === "review"}
      <Review {phone} session={route.session} />
    {:else if route.screen === "tasks"}
      <Tasks {phone} />
    {:else if route.screen === "coordinator"}
      <Coordinator {phone} project={route.project} {seen} {back} />
    {:else if route.screen === "computer"}
      <Computer {phone} name={identity.name} onForgotten={forgotten} />
    {:else}
      <Home {phone} {seen} />
    {/if}
    {#if tab}<TabBar current={tab} waiting={waitingTasks(phoneNeeds(phone))} />{/if}
  {/if}
</main>

<style>
  /* The whole of what the keyboard leaves visible, and no more. */
  main {
    position: fixed;
    inset: var(--vvtop, 0) 0 auto;
    height: var(--vvh, 100dvh);
    max-width: 560px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
  }
  /* Pairing and the screens before it scroll as one page. */
  .page {
    flex: 1;
    overflow-y: auto;
    padding: max(var(--sp-4), env(safe-area-inset-top)) var(--sp-4) max(var(--scroll-end), env(safe-area-inset-bottom));
  }
  .center {
    text-align: center;
    padding-top: 20vh;
  }
  [role="status"].center {
    margin: auto;
  }
  .center p {
    margin-inline: auto;
    max-width: 32ch;
  }
  .paste {
    display: grid;
    gap: var(--sp-3);
    text-align: start;
    margin-top: var(--sp-6);
  }
  h1 {
    font: var(--t-title1);
  }
  p {
    color: var(--text-2);
  }
</style>
