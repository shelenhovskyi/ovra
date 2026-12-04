<script lang="ts">
// A project's name, with the repository it sits in before it, quiet
// ("tgym / ios"): a folder's name alone says too little when it is a part of
// a bigger repository. The repository's name gives way first when space runs out.
import type { Project } from "../lib/protocol";

let { project }: { project: Pick<Project, "name" | "parent"> } = $props();
</script>

<span class="pname"
  >{#if project.parent}<span class="parent">{project.parent}</span><span class="slash" aria-hidden="true">/</span
    >{/if}<span class="own">{project.name}</span></span
>

<style>
  .pname {
    display: inline-flex;
    min-width: 0;
    max-width: 100%;
  }
  .parent,
  .own {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .parent {
    flex: 0 100 auto;
    min-width: 2ch;
    color: var(--text-2);
    font-weight: 400;
  }
  .slash {
    flex: none;
    padding: 0 0.3em;
    color: var(--text-3);
    font-weight: 400;
  }
  .own {
    flex: 0 1 auto;
    min-width: 0;
  }
</style>
