<script lang="ts">
// A PDF an agent made (a report, a document), shown by the web view's own
// PDF reader from a blob: URL in a frame. Where the page may not frame
// blob: URLs (its Content-Security-Policy) the frame stays empty; the
// policy's report turns it into a line with the file's own app, one press.
let { base64, path, onopen }: { base64: string; path: string; onopen?: () => void } = $props();

const name = $derived(path.slice(path.lastIndexOf("/") + 1));
let src = $state<string | null>(null);
let blocked = $state(false);

$effect(() => {
  const bytes = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
  const url = URL.createObjectURL(new Blob([bytes], { type: "application/pdf" }));
  src = url;
  blocked = false;
  const refused = (event: SecurityPolicyViolationEvent) => {
    if (event.blockedURI.startsWith("blob:")) blocked = true;
  };
  document.addEventListener("securitypolicyviolation", refused);
  return () => {
    document.removeEventListener("securitypolicyviolation", refused);
    URL.revokeObjectURL(url);
  };
});
</script>

{#if blocked}
  <p class="note" data-testid="pdf-fallback">
    {name} cannot be shown here.
    {#if onopen}<button class="btn sm" type="button" onclick={onopen}>Open in default app</button>{/if}
  </p>
{:else if src}
  <iframe class="pdf" data-testid="pdf-view" title={name} {src}></iframe>
{/if}

<style>
  .pdf {
    display: block;
    width: 100%;
    height: 100%;
    min-height: 480px;
    border: 0;
    background: var(--s1);
  }
  .note {
    margin: 0;
    padding: var(--sp-3);
    color: var(--text-2);
    font-size: var(--fs-ui);
  }
</style>
