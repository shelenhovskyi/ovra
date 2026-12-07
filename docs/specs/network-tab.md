# Network tab and mocks

Item 3 of the agent tools list. The owner took it on 2026-12-06, with HTTPS
inspection behind a switch and a card the first time it is needed. Stream
S3. This is security code (netproxy), so an independent reviewer checks
each step.

## Problem

When a task's app talks to an API, neither the person nor the agent sees
those requests in one place. The agent browser already records its own
requests (`browser_network`, `browser_request`, `browser_har`) and can
answer with made-up responses (`browser_route`). Requests from the task's
servers, tests and scripts are not recorded anywhere. Today a sandboxed
session's traffic goes through the netproxy, which sees each host it lets
through and each one it refuses, and nothing more.

## What the person sees

A side tab named **Network**. It is opt-in like Monitor and appears only
once the task has made a request. It shows one row per request:

- the time, method, host and path, the status, the size and how long it
  took;
- a dim **tunnel** row for HTTPS that Ovra does not inspect, with only the
  host and port.

Filters: All, Failed, Mocked.

Clicking a row opens its headers and body:

- `Authorization`, cookies and other credential headers show as
  `(hidden)`;
- bodies are kept only for hosts on the task's list (its servers, the
  project's allowlist).

**Mock this** on a row makes a rule from it, with the same method and URL
and the recorded status and body, which the person can edit. Rules show
above the list. Each rule has a switch and is removed with one press.

## For agents

These tools are in the `network` group and load on search:

- `net_requests {since?, host?, failed?, limit?}`: the rows, as untrusted
  data.
- `net_request {id}`: one request in full, with credentials hidden and
  the body cut at 64 KiB.
- `net_mock {method?, url, status, body?, content_type?}` and
  `net_unmock {id}`: rules for the task, shown to the person in the tab.

## Where requests are recorded

1. **The agent browser** (CDP, which already exists). Its rows and its
   routes join the tab: `browser_route` rules are mocks.
2. **The netproxy**, for sandboxed sessions and their server pods:
   - plain `http://` requests in full;
   - CONNECT tunnels as host, port, bytes and duration.
3. **HTTPS inspection** (step 3). For the task's own hosts, the netproxy
   ends TLS with the session's CA, which already exists for secrets, and
   records the request. This happens only while the project's **Inspect
   HTTPS** switch is on. The first time an agent asks for it
   (`net_requests` on a tunnel), the person gets a card that turns it on.
   Hosts that a secret is bound to are never inspected.
4. **Without a sandbox** (step 4, the owner decides). The task's servers
   and long runs get `HTTP_PROXY` and `HTTPS_PROXY` pointing to a
   recording-only proxy of the session. That proxy has no allowlist, lets
   everything through and only records. The agent's own CLI is never
   pointed at it.

## Steps

1. Recording in the netproxy (plain HTTP plus tunnels), the core ring per
   task, `net.requests` and `net.request`, the Network tab with the browser's
   rows, and `net_requests` / `net_request`.
2. Mocks: core rules applied by the netproxy to plain HTTP and to inspected
   HTTPS, browser routes listed as mocks, `net_mock` / `net_unmock`, and
   "Mock this".
3. The Inspect HTTPS switch, its card, and TLS end for task hosts.
4. The recording proxy for tasks without a sandbox (owner's decision).

## Limits

- At most 2,000 requests per session and 40,000 in all; past that the
  session written to longest ago goes first, whole. Bodies (step 2) at most
  64 KiB each.
- Nothing is written to disk, and nothing is kept past the session's end
  plus one hour.
- A page's requests are read when the tab or an agent reads, and once more
  before Ovra closes the page or the session ends. A request that never ends (a stream) holds
  up no other; one the browser no longer keeps is forgotten.
