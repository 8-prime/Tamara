<script lang="ts">
  import { onMount, tick } from "svelte";
  import { api, errorMessage, errorStatus } from "./api.ts";
  import { AccountNoticesSchema, LegalDocumentSchema } from "./models.ts";
  import type { AccountNotices, LegalDocument } from "./models.ts";
  import { adminNoticeText, privacyPending, privacyPrompt } from "./privacy.ts";

  // Shown after sign-in. Neither notice blocks the app: the privacy notice can
  // be postponed, but stays visible as a banner until it is acknowledged.
  let notices = $state<AccountNotices | null>(null),
    legal = $state<LegalDocument | null>(null),
    error = $state(""),
    busy = $state(false);
  let dialog = $state<HTMLDialogElement>();

  async function load() {
    notices = await api(AccountNoticesSchema, "/auth/me/notices");
    if (privacyPending(notices)) {
      legal = await api(LegalDocumentSchema, "/legal/privacy");
      await tick();
      if (!dialog?.open) dialog?.showModal();
    }
  }
  onMount(() => {
    load().catch(() => {
      // Notices are informational; a failed load must not disturb the app.
    });
  });

  async function acknowledge() {
    if (!legal) return;
    busy = true;
    error = "";
    try {
      await api("/auth/me/privacy", {
        method: "PUT",
        body: JSON.stringify({ version: legal.version }),
      });
      dialog?.close();
      await load();
    } catch (e) {
      if (errorStatus(e) === 409) {
        error = errorMessage(e);
        await load().catch(() => {});
      } else error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
  async function dismiss(id: string) {
    try {
      await api(`/auth/me/notices/${encodeURIComponent(id)}`, { method: "DELETE" });
    } catch (e) {
      if (errorStatus(e) !== 404) {
        error = errorMessage(e);
        return;
      }
    }
    if (notices)
      notices = {
        ...notices,
        admin_actions: notices.admin_actions.filter((n) => n.id !== id),
      };
  }
</script>

{#if notices}
  {#each notices.admin_actions as action (action.id)}
    <div class="account-notice" role="status">
      <p>
        {adminNoticeText(action.kind, action.created_at)}
        <span class="muted">Falls du das nicht erwartet hast, wende dich an deine Schulleitung.</span>
      </p>
      <button type="button" class="secondary" onclick={() => dismiss(action.id)}>Ausblenden</button>
    </div>
  {/each}
  {#if privacyPending(notices) && legal}
    <div class="account-notice" role="status">
      <p>{privacyPrompt(notices)}</p>
      <button type="button" class="primary" onclick={() => dialog?.showModal()}>Jetzt lesen</button>
    </div>
    <dialog bind:this={dialog} aria-labelledby="privacy-notice-title">
      <div class="modal-content">
        <h2 id="privacy-notice-title">Datenschutzhinweise</h2>
        <p>{privacyPrompt(notices)}</p>
        {#if error}<div class="alert" role="alert">{error}</div>{/if}
        <!-- Server-rendered from a sanitized Markdown subset (backend/src/markdown.rs). -->
        <div class="privacy-text">{@html legal.html}</div>
        <div class="modal-actions">
          <button type="button" class="secondary" disabled={busy} onclick={() => dialog?.close()}>Später</button>
          <button type="button" class="primary" disabled={busy} onclick={acknowledge}>Zur Kenntnis genommen</button>
        </div>
      </div>
    </dialog>
  {/if}
{/if}

<style>
  .account-notice {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    margin-bottom: 14px;
    padding: 12px 15px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--pale);
    font-size: 13px;
  }
  .account-notice p {
    margin: 0;
  }
  .account-notice span {
    display: block;
    font-size: 12px;
  }
  .account-notice button {
    flex: none;
  }
  dialog {
    max-width: 720px;
  }
  .privacy-text {
    max-height: min(55vh, 520px);
    overflow: auto;
    padding: 4px 14px;
    border: 1px solid var(--line);
    border-radius: 8px;
    font-size: 13px;
    line-height: 1.6;
    overflow-wrap: anywhere;
  }
  .privacy-text :global(h1) {
    font-size: 18px;
    margin: 12px 0;
  }
  .privacy-text :global(h2) {
    font-size: 15px;
    margin: 16px 0 6px;
  }
  .privacy-text :global(blockquote) {
    margin: 0 0 12px;
    padding: 8px 12px;
    border-left: 3px solid var(--green);
    background: var(--pale);
  }
  @media (max-width: 600px) {
    .account-notice {
      flex-direction: column;
      align-items: stretch;
    }
  }
</style>
