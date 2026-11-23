<script lang="ts">
  import { onMount } from "svelte";
  import { api, errorMessage } from "./api.ts";
  import { LegalDocumentSchema } from "./models.ts";
  import type { LegalDocument } from "./models.ts";
  import { legalPages, type LegalPage } from "./privacy.ts";
  import LegalLinks from "./LegalLinks.svelte";
  import Icon from "./Icon.svelte";
  interface Props {
    page: LegalPage;
  }
  let { page }: Props = $props();
  let legal = $state<LegalDocument | null>(null),
    error = $state("");
  onMount(async () => {
    document.title = `${legalPages[page].title} · Tamara`;
    try {
      legal = await api(LegalDocumentSchema, `/legal/${page}`);
    } catch (e) {
      error = errorMessage(e);
    }
  });
</script>

<main class="legal-page">
  <header>
    <a class="wordmark" href="/"
      ><span class="brand-mark"><Icon name="leaf" size={29} /></span>Tamara</a
    >
    <a href="/">Zurück zu Tamara</a>
  </header>
  {#if error}<div class="alert" role="alert">{error}</div>
  {:else if !legal}<p class="muted">Wird geladen …</p>
  {:else}
    {#if legal.is_default}<p class="info-box" role="note">
        Dies ist die eingebaute Mustervorlage. Die Angaben in eckigen Klammern
        sind noch nicht ausgefüllt.
      </p>{/if}
    <!-- The server renders a Markdown subset and escapes all raw HTML (backend/src/markdown.rs). -->
    <article class="legal-text">{@html legal.html}</article>
    {#if page === "privacy"}<p class="muted version">
        Fassung {legal.version.slice(0, 12)}
      </p>{/if}
  {/if}
  <footer><LegalLinks newTab={false} /></footer>
</main>

<style>
  .legal-page {
    max-width: 760px;
    margin: 0 auto;
    padding: 32px 24px 48px;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    margin-bottom: 28px;
    font-size: 13px;
  }
  .legal-text {
    line-height: 1.7;
    overflow-wrap: anywhere;
  }
  .legal-text :global(h1) {
    font-size: 28px;
    font-weight: 500;
    margin: 0 0 18px;
  }
  .legal-text :global(h2) {
    font-size: 19px;
    font-weight: 600;
    margin: 28px 0 8px;
  }
  .legal-text :global(h3) {
    font-size: 15px;
    margin: 20px 0 6px;
  }
  .legal-text :global(p),
  .legal-text :global(ul),
  .legal-text :global(ol) {
    margin: 0 0 12px;
  }
  .legal-text :global(blockquote) {
    margin: 0 0 18px;
    padding: 10px 14px;
    border-left: 3px solid var(--green);
    background: var(--pale);
  }
  .legal-text :global(blockquote p) {
    margin: 0;
  }
  .version {
    font-size: 11px;
    margin-top: 24px;
  }
  footer {
    margin-top: 36px;
    padding-top: 16px;
    border-top: 1px solid var(--line);
  }
</style>
