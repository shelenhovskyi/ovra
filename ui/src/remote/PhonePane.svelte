<script lang="ts">
// Settings > Phone: turn phone access on, pair a phone with a QR code and
// forget phones. Off until the person turns it on; only this Wi-Fi.
import { untrack } from "svelte";
import type { AccessSwitches } from "../lib/protocol";
import { useOvra } from "../shell/context";
import { PhoneAccess, seen, timeLeft } from "./phone.svelte";

const { transport } = useOvra();
const phone = new PhoneAccess(transport);

$effect(() => untrack(() => phone.follow()));

let address = $state("");
const addresses = $derived(phone.status?.addresses ?? []);
const on = $derived(!!phone.status?.enabled);

/** Seconds left on the pairing code, counted down while it shows. */
let left = $state(0);
$effect(() => {
  const pairing = phone.pairing;
  if (!pairing) return;
  const until = Date.now() + pairing.expires_in * 1000;
  left = pairing.expires_in;
  const timer = setInterval(() => {
    left = Math.round((until - Date.now()) / 1000);
    if (left <= 0) phone.pairing = null;
  }, 1000);
  return () => clearInterval(timer);
});

/**
 * Every phone scans the certificate page first: Safari warns on the
 * pairing page until the phone trusts it. Once the page reaches Ovra over
 * HTTPS (at once on a phone set up before), or the person says it is set
 * up, the pane moves on to the pairing code.
 */
let step = $state<"certificate" | "pair">("certificate");
$effect(() => {
  if (phone.pairing) step = "certificate";
});
$effect(() => {
  if (phone.certificateTrusted) step = "pair";
});

/** "Change access from the phone" (ADR 0014, amendment 2026-12-07): this computer's, off by default. */
let switches = $state<AccessSwitches | null>(null);
$effect(() =>
  untrack(() => {
    void transport.call({ method: "agents.access_switches" }).then(
      ({ data }) => (switches = data),
      () => undefined,
    );
  }),
);

async function setPhoneAccess(on: boolean): Promise<void> {
  if (!switches) return;
  switches = (await transport.call({ method: "agents.set_access_switches", params: { phone_access: on } })).data;
}

const fingerprintEnd = $derived(phone.pairing?.certificate_fingerprint.split(" ").slice(-2).join(" ") ?? "");
const svg = (text: string) => `data:image/svg+xml;charset=utf-8,${encodeURIComponent(text)}`;
const qr = $derived(
  phone.pairing ? svg(step === "certificate" ? phone.pairing.certificate_qr_svg : phone.pairing.qr_svg) : "",
);
</script>

{#if phone.status}
  <div class="phone" data-testid="phone-pane">
    <label class="check">
      <input
        type="checkbox"
        checked={on}
        onchange={(e) => void phone.setEnabled(e.currentTarget.checked, address || undefined)}
        data-testid="phone-enabled"
      />
      Let my phones connect over this Wi-Fi
    </label>
    {#if addresses.length > 1}
      <label class="field">
        <span>Network address</span>
        <select bind:value={address} onchange={() => on && void phone.setEnabled(true, address || undefined)}>
          {#each addresses as a (a)}<option value={a}>{a}</option>{/each}
        </select>
      </label>
    {/if}
    {#if on && phone.status.url}
      <p class="hint" data-testid="phone-url">Phones open {phone.status.url}</p>
    {:else if on && phone.status.problem}
      <p class="error" role="alert">{phone.status.problem}</p>
    {:else if !on && addresses.length === 0}
      <p class="hint">Connect this computer to your home or office Wi-Fi first.</p>
    {/if}

    {#if on && phone.status.url}
      {#if phone.pairing}
        <section class="pairing" aria-label="Pair a phone" data-testid="phone-pairing">
          {#if step === "certificate"}
            <img src={qr} alt="QR code for Ovra's certificate" width="220" height="220" />
            <ol>
              <li>Scan the code with the phone's camera.</li>
              <li>Follow the steps on the phone. The pairing code shows here once the phone trusts Ovra.</li>
            </ol>
            <p class="hint" title={phone.pairing.certificate_url}>
              Ovra's certificate fingerprint ends in
              <span class="mono">{fingerprintEnd}</span>.
            </p>
            <button class="btn" type="button" onclick={() => (step = "pair")} data-testid="phone-certificate-done"
              >Already set up</button
            >
          {:else}
            <img src={qr} alt="QR code for pairing a phone" width="220" height="220" />
            <ol>
              <li>Scan this code with the phone's camera.</li>
              <li>Allow the phone when it shows the same four digits.</li>
            </ol>
            <button class="link" type="button" onclick={() => (step = "certificate")} data-testid="phone-certificate"
              >New phone? Install Ovra's certificate first</button
            >
          {/if}
          <p class="hint" data-testid="phone-pairing-left">The code works for {timeLeft(left)}, for one phone.</p>
          <button class="btn" type="button" onclick={() => (phone.pairing = null)}>Done</button>
        </section>
      {:else}
        <button type="button" class="btn primary" onclick={() => void phone.startPairing()} data-testid="phone-pair"
          >Pair a phone</button
        >
      {/if}
    {/if}

    {#if phone.devices.length > 0}
      <h3>Paired phones</h3>
      <ul class="devices" data-testid="phone-devices">
        {#each phone.devices as device (device.id)}
          <li>
            <span class="name">{device.name}</span>
            <span class="seen">{seen(device)}</span>
            <button class="btn danger sm" type="button" onclick={() => void phone.forget(device.id)} aria-label={`Forget ${device.name}`}
              >Forget</button
            >
          </li>
        {/each}
      </ul>
    {/if}
    {#if on && switches}
      <label class="check" title="Off: a phone changes a task's access only when its agent asks, and never to Full access or Bypass.">
        <input
          type="checkbox"
          checked={switches.phone_access}
          onchange={(e) => {
            const input = e.currentTarget;
            void setPhoneAccess(input.checked).catch(() => (input.checked = switches?.phone_access ?? false));
          }}
          data-testid="phone-access-switch"
        />
        Change access from the phone, Full access and Bypass too
      </label>
    {/if}
    {#if phone.error}<p class="error" role="alert">{phone.error}</p>{/if}
    <p class="hint">Answers requests, replies and stops tasks. No files, commands, new agents or settings.</p>
    <p class="hint">Off after 7 days without a phone; a phone unseen for 30 days is forgotten.</p>
  </div>
{/if}

<style>
  .phone {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    max-width: 480px;
  }
  .check {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
  }
  .field {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
  }
  .field span {
    min-width: 160px;
    color: var(--text-2);
  }
  p,
  ol {
    margin: 0;
  }
  ol {
    padding-left: var(--sp-4);
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
  }
  .hint {
    font: var(--t-small);
    color: var(--text-2);
  }
  .error {
    color: var(--danger);
  }
  .mono {
    font-family: var(--mono);
    font-weight: 500;
    word-break: break-all;
  }
  .pairing {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    align-items: flex-start;
    margin-top: var(--sp-2);
  }
  .pairing img {
    padding: var(--sp-2);
    background: #fff;
    border-radius: var(--r-md);
  }
  h3 {
    margin: var(--sp-3) 0 0;
    font: var(--t-small);
    font-weight: 600;
    color: var(--text-2);
  }
  .devices {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .devices li {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    height: var(--row);
  }
  .name {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .seen {
    font: var(--t-small);
    color: var(--text-2);
  }
  .primary {
    align-self: flex-start;
  }
  .link {
    padding: 0;
    border: 0;
    background: none;
    color: var(--accent);
    font: var(--t-small);
    cursor: pointer;
  }
</style>
