# Public links to dev servers (item 28)

Status: building (2026-12-06). Owner took item 28 behind a switch and a
first-try card (agent tools by domain, 2026-12-06).

## What it is for

A webhook from Stripe, GitHub or Telegram, or a phone outside the local
network, needs to reach a dev server on this computer. An agent opens a
public link to one of the project's dev servers through the person's own
`cloudflared` (a quick tunnel, no account) or, when that is missing,
`ngrok` (the person's signed-in ngrok). Ovra installs neither.

## Tools

In a new tool group `tunnel` (prefix `tunnel_`), worker only:

- `tunnel_open {server}`: a running server of the agent's own work dir, by
  its name in `.ovra/servers.json`. Answers the public `https://` URL.
  Opening one that is already open answers its URL again.
- `tunnel_close {server}`: closes it.

Refused in research and planning sessions. A server that runs in a
sandbox pod has no port on this computer; v1 refuses it ("runs inside the
sandbox; a public link needs a server on this computer"). `tunnel_close`
closes the link of any session of the same work dir.

## Who decides

Anyone with the link reaches the server, so this is off until the person
says so:

- The first `tunnel_open` in a project shows a card: "Open a public link to
  web?" with the reason "Anyone with the link can reach this server until
  you stop it." Allow opens this one; **Always allow** saves the rule
  `PublicLink` (allow) in the project's policy, which is the switch: later
  links open without a card. Settings > Access lists the rule; removing
  it turns the switch off. Deny tells the agent the person said no.
- As everywhere in the policy, a `PublicLink` deny rule wins, then an
  ask rule (a card each time), then allow. A `PublicLink` rule has no
  match: it covers every server of the project.
- Bypass opens without a card, as it does everything.
- The server is read again after the card and after the program gave
  its link: one that stopped or restarted meanwhile gets no link.
- Each open and close goes to the audit log (`public_link_opened`,
  `public_link_closed` with who or what closed it).

## Where the person sees it

The Preview tab shows each open link of the shown server as one line,
"Public: <url>" with Stop (`tunnels.close`). A link closes when the
person stops it, when the agent closes it, when its server stops, ends
or restarts (any change of the server wakes a check of its current
state, so a missed event keeps nothing open), when the session that
opened it ends, and when Ovra quits (`PersonTunnels::close_all` from the
app's exit and the daemon's shutdown). The program leads its own
process group, and the whole group is killed, so a wrapper's child goes
too. If Ovra crashes, the program keeps running (no parent-death signal
without unsafe code; Windows kills only the program itself).

## Protocol

`tunnels.*` (`crates/core/src/protocol/tunnels.rs`): `tunnels.list
{project}` answers the open links; `tunnels.close {project, id}`; event
`tunnels.changed {project}`.

## Service

`Tunnels` in `services.rs` (`open(id, port) -> url`, `close(id)`), a fake,
and `crates/tunnel` (`PersonTunnels`): runs `cloudflared tunnel
--no-autoupdate --url http://localhost:<port>` and reads the
`trycloudflare.com` URL from its output, or `ngrok http <port> --log stdout
--log-format json` and reads the `url` of its "started tunnel" line; 30 s
to answer, else it is stopped. Without a shell, killed on drop.

## Known gaps

- ngrok's local agent API (`127.0.0.1:4040`) can start more tunnels;
  only processes already outside the sandbox reach it.
- A definition whose port belongs to something else (Ovra's own
  headless port) reads as ready once the port answers; only servers the
  person saw or a Full-access agent started run on the host.

## Not in this step

Links to servers in a sandbox pod (a host relay), custom domains, auth in
front of the link, links that outlive Ovra.
