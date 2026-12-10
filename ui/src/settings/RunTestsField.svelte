<script lang="ts">
// Settings > Extras: run marks beside the tests in the editor
// (docs/specs/editor-tests.md). Off by default, so the gutter stays plain.
import { editorPrefs } from "../editor/prefs.svelte";
</script>

<div class="xrow">
  <span class="text">
    <label for="editor-run-tests">Run tests from the editor</label>
    <span class="hint" id="editor-run-tests-why">A ▶ beside each test; a failed one offers Fix.</span>
  </span>
  <input
    id="editor-run-tests"
    type="checkbox"
    role="switch"
    bind:checked={editorPrefs.runTests}
    aria-describedby="editor-run-tests-why"
    data-testid="run-tests-switch"
  />
</div>
