<script lang="ts">
  import { legalPages } from "./privacy.ts";
  interface Props {
    /** Opens the pages in a new tab so forms and unsaved work stay intact. */
    newTab?: boolean;
  }
  let { newTab = true }: Props = $props();
</script>

<nav class="legal-links" aria-label="Rechtliches">
  {#each Object.values(legalPages) as page (page.path)}<a
      href={page.path}
      target={newTab ? "_blank" : undefined}
      rel={newTab ? "noopener" : undefined}>{page.title}</a
    >{/each}
</nav>

<style>
  .legal-links {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 16px;
    font-size: 11px;
  }
  .legal-links a {
    color: var(--muted);
  }
  .legal-links a:hover {
    color: var(--green);
  }
</style>
