<script lang="ts">
// What an answer did, in the place of the buttons that gave it ("Kept just
// now. Nothing else needs you."). Plain text that takes the focus when it
// appears, so the keyboard is never left on the page with the buttons gone.
// `focus` false: the buttons were elsewhere and the focus stays where it is.
let { text, focus = true }: { text: string; focus?: boolean } = $props();

let line: HTMLParagraphElement;
$effect(() => {
  if (focus) line.focus();
});
</script>

<p class="result" role="status" tabindex="-1" bind:this={line}>{text}</p>

<style>
  .result {
    margin: 0;
    min-width: 0;
    color: var(--text-2);
    font: var(--t-small);
    overflow-wrap: anywhere;
    animation: result-in var(--dur-2) var(--ease-out);
  }
  @keyframes result-in {
    from {
      opacity: 0;
    }
  }
  .result:focus {
    outline: 0;
  }
</style>
