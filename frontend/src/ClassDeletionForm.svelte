<script lang="ts">
  import { api, errorMessage } from "./api.ts";
  import type { ClassroomDeletion } from "./models.ts";
  import { deletionSummary } from "./retention.ts";
  interface Props {
    deletion: ClassroomDeletion;
    busy?: boolean;
    onback: () => void;
    ondeleted: () => void;
  }
  let { deletion, busy = $bindable(false), onback, ondeleted }: Props = $props();
  let password = $state(""), confirmation = $state(false), error = $state("");
  const summary = $derived(deletionSummary(deletion));

  async function remove(event: SubmitEvent) {
    event.preventDefault();
    if (!confirmation) return;
    busy = true;
    error = "";
    try {
      await api(`/classrooms/${deletion.id}`, {
        method: "DELETE",
        body: JSON.stringify({ password, student_count: deletion.student_count }),
      });
      password = "";
      ondeleted();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

<form onsubmit={remove}>
  {#if error}<div class="alert" role="alert">{error}</div>{/if}
  <p>
    <strong>{deletion.name} ({deletion.school_year})</strong> wird mit allen Daten endgültig gelöscht – auch für
    {deletion.teacher_count > 1 ? `${deletion.teacher_count - 1} mitarbeitende Lehrkraft/Lehrkräfte` : "alle Lehrkräfte"}.
    Dazu gehören:
  </p>
  <ul>
    {#each summary as part (part)}<li>{part}</li>{:else}<li>Keine weiteren Einträge</li>{/each}
  </ul>
  <p>
    Elterngespräche der Kinder werden mit ihren Dokumenten gelöscht. Allgemeine Konferenznotizen bleiben ohne
    Klassenzuordnung erhalten. Bestehende Serversicherungen werden dadurch nicht geändert.
  </p>
  <label
    >Dein aktuelles Passwort<input
      type="password"
      bind:value={password}
      autocomplete="current-password"
      maxlength="256"
      required
    /></label
  >
  <label class="confirm"
    ><input type="checkbox" bind:checked={confirmation} required /> Ich habe die Folgen geprüft. Die Löschung kann nicht
    rückgängig gemacht werden.</label
  >
  <div class="modal-actions">
    <button type="button" class="secondary" disabled={busy} onclick={onback}>Zurück</button><button
      class="primary danger"
      disabled={busy || !confirmation}>Klasse endgültig löschen</button
    >
  </div>
</form>

<style>
  .confirm {
    flex-direction: row;
    align-items: flex-start;
    gap: 10px;
    font-weight: 500;
  }
</style>
