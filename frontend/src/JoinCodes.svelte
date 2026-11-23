<script lang="ts">
  // Fields and list for the "Registrierungscodes" dialog. App.svelte owns the
  // surrounding form and submits `draft` through codeRequest().
  import type { Invitation, InvitationResult } from "./models.ts";
  import {
    canRevoke,
    joinLink,
    kindLabel,
    MAX_USES,
    statusLabel,
    usesLabel,
    type CodeDraft,
  } from "./join-codes.ts";

  interface Props {
    draft: CodeDraft;
    invitations: Invitation[];
    created: InvitationResult | null;
    busy: boolean;
    onrevoke: (id: string) => void;
  }
  let { draft = $bindable(), invitations, created, busy, onrevoke }: Props = $props();
  let expanded = $state<Set<string>>(new Set()),
    copied = $state(""),
    copyError = $state("");
  const link = $derived(created ? joinLink(window.location.origin, created.token) : "");

  function dateTime(seconds: number) {
    return new Date(seconds * 1000).toLocaleString("de-DE", { dateStyle: "medium", timeStyle: "short" });
  }
  function toggle(id: string) {
    const next = new Set(expanded);
    if (!next.delete(id)) next.add(id);
    expanded = next;
  }
  async function copy(text: string, what: string) {
    copyError = "";
    try {
      await navigator.clipboard.writeText(text);
      copied = what;
    } catch {
      copyError = "Kopieren nicht möglich. Bitte markieren und manuell kopieren.";
    }
  }
  $effect(() => {
    void created;
    copied = "";
    copyError = "";
  });
</script>

<p>
  Erstelle einen Code für neue Lehrkräfte. Einmalige Codes gelten für genau ein Konto, mehrfach verwendbare
  Codes für ein ganzes Kollegium. Ein Code ist höchstens 90 Tage gültig und wird nur direkt nach dem Erstellen
  vollständig angezeigt.
</p>
<label
  >Bezeichnung<input bind:value={draft.label} required maxlength="120" placeholder="z. B. Kollegium Grundschule Nord" /></label
>
<fieldset class="code-kind">
  <legend>Verwendung</legend>
  <label class="choice"><input type="radio" bind:group={draft.kind} value="single" /> Einmalig (eine Lehrkraft)</label>
  <label class="choice"><input type="radio" bind:group={draft.kind} value="reusable" /> Mehrfach verwendbar</label>
</fieldset>
<div class="code-window">
  <label>Gültig ab<input type="datetime-local" bind:value={draft.validFrom} /></label>
  <label>Gültig bis<input type="datetime-local" bind:value={draft.validUntil} required /></label>
</div>
{#if draft.kind === "reusable"}<label
    >Höchstzahl an Registrierungen<input
      type="number"
      min="1"
      max={MAX_USES}
      step="1"
      bind:value={draft.maxUses}
      placeholder="unbegrenzt"
    /></label
  >{/if}

{#if created}
  <div class="info-box" role="status">
    {created.kind === "reusable"
      ? "Teile diesen Code oder Link mit allen Lehrkräften, die sich registrieren sollen."
      : "Gib diesen Code oder Link vertraulich an die eingeladene Lehrkraft weiter."}
    Gültig {dateTime(created.valid_from)} bis {dateTime(created.expires_at)}{created.max_uses && created.kind === "reusable"
      ? `, für höchstens ${created.max_uses} Registrierungen`
      : ""}. Er wird nicht noch einmal angezeigt.
  </div>
  <div class="invitation-token" aria-label="Neuer Registrierungscode">{created.token}</div>
  <div class="code-copy">
    <input readonly aria-label="Registrierungslink" value={link} onfocus={(e) => e.currentTarget.select()} />
    <button type="button" class="secondary" onclick={() => copy(created.token, "code")}
      >{copied === "code" ? "Kopiert ✓" : "Code kopieren"}</button
    >
    <button type="button" class="secondary" onclick={() => copy(link, "link")}
      >{copied === "link" ? "Kopiert ✓" : "Link kopieren"}</button
    >
  </div>
  {#if copyError}<small class="muted" role="alert">{copyError}</small>{/if}
{/if}

<div class="invite-list">
  {#each invitations as inv (inv.id)}<div class="collaborator code-row">
      <div>
        <strong>{inv.label}</strong>
        <span class="role-tag">{kindLabel(inv.kind)}</span>
        <span class="code-status" data-status={inv.status}>{statusLabel(inv.status)}</span>
        <small>{dateTime(inv.valid_from)} – {dateTime(inv.expires_at)}</small>
        <small
          >Registrierungen: {usesLabel(inv)}{inv.revoked_at ? ` · widerrufen am ${dateTime(inv.revoked_at)}` : ""}</small
        >
      </div>
      {#if inv.redemptions.length}<button
          type="button"
          class="text-button"
          aria-expanded={expanded.has(inv.id)}
          onclick={() => toggle(inv.id)}>{expanded.has(inv.id) ? "Konten ausblenden" : "Konten anzeigen"}</button
        >{/if}
      {#if canRevoke(inv)}<button
          type="button"
          class="text-button danger-text"
          onclick={() => onrevoke(inv.id)}
          disabled={busy}>Widerrufen</button
        >{/if}
      {#if expanded.has(inv.id)}<ul class="redemptions">
          {#each inv.redemptions as r, i (i)}<li>
              <span>{r.name ?? "Gelöschtes Konto"}</span><small>{dateTime(r.redeemed_at)}</small>
            </li>{/each}
        </ul>{/if}
    </div>{:else}<p class="muted">Noch keine Registrierungscodes.</p>{/each}
</div>

<style>
  .code-kind {
    border: 0;
    padding: 0;
    margin: 14px 0 0;
    display: flex;
    flex-wrap: wrap;
    gap: 6px 18px;
  }
  .code-kind legend {
    font-size: 11px;
    margin-bottom: 6px;
  }
  .choice {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
  }
  .choice input {
    width: auto;
    margin: 0;
  }
  .code-window {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
    gap: 0 12px;
  }
  .code-copy {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 10px;
  }
  .code-copy input {
    flex: 1 1 220px;
    min-width: 0;
    margin: 0;
  }
  .code-row .role-tag {
    margin-left: 6px;
  }
  .code-status {
    font-size: 9px;
    margin-left: 6px;
    color: var(--muted);
  }
  .code-status[data-status="active"] {
    color: #4d7a2a;
    font-weight: 600;
  }
  .redemptions {
    flex-basis: 100%;
    list-style: none;
    margin: 4px 0 0;
    padding: 0 0 0 12px;
    border-left: 2px solid var(--line);
  }
  .redemptions li {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    padding: 3px 0;
  }
  .redemptions small {
    color: var(--muted);
  }
</style>
