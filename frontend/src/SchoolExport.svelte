<script lang="ts">
  import { onMount } from "svelte";
  import { errorMessage } from "./api.ts";
  import { downloadExport, schoolExportPath } from "./exports.ts";
  interface Props {
    email: string;
    onclose: () => void;
  }
  let { email, onclose }: Props = $props();
  let dialog: HTMLDialogElement;
  let password = $state(""),
    busy = $state(false),
    error = $state(""),
    done = $state("");
  onMount(() => dialog.showModal());

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    error = "";
    done = "";
    try {
      done = await downloadExport(schoolExportPath, "Tamara-Gesamtexport.zip", { password });
      password = "";
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

<dialog
  bind:this={dialog}
  aria-labelledby="school-export-title"
  oncancel={(e) => {
    if (busy) e.preventDefault();
  }}
  onclose={onclose}
>
  <form class="modal-content" onsubmit={submit}>
    <div class="modal-top">
      <span class="eyebrow">ADMINISTRATION</span><button
        type="button"
        class="icon-button"
        disabled={busy}
        onclick={() => dialog.close()}
        aria-label="Dialog schließen">×</button
      >
    </div>
    <h2 id="school-export-title">Gesamtexport</h2>
    {#if error}<div class="alert" role="alert">{error}</div>{/if}
    <p>
      Lädt alle Daten dieser Tamara-Installation als ZIP-Archiv herunter, zum
      Beispiel zur Rückgabe an die Schule bei Vertragsende: eine JSON-Datei je
      Tabelle, Arbeitsblätter und Dokumente als Dateien sowie eine
      Formatbeschreibung (README.txt).
    </p>
    <p class="muted">
      Passwörter, Sitzungen und andere Zugangsgeheimnisse sind nicht enthalten.
      Das Archiv enthält personenbezogene Daten von Kindern und Lehrkräften:
      nur verschlüsselt speichern und weitergeben. Der Export wird protokolliert.
    </p>
    {#if done}
      <div class="info-box" role="status">Der Gesamtexport wurde als {done} heruntergeladen.</div>
    {/if}
    <input class="sr-only" type="email" value={email} autocomplete="username" readonly tabindex="-1" aria-hidden="true" />
    <label
      >Dein Passwort zur Bestätigung<input
        type="password"
        bind:value={password}
        autocomplete="current-password"
        maxlength="256"
        required
      /></label
    >
    <div class="modal-actions">
      <button type="button" class="secondary" disabled={busy} onclick={() => dialog.close()}>Schließen</button
      ><button class="primary" disabled={busy}
        >{busy ? "Export wird erstellt …" : "Gesamtexport herunterladen"}</button
      >
    </div>
  </form>
</dialog>

<style>
  dialog {
    width: min(560px, calc(100vw - 32px));
  }
  .info-box,
  .alert {
    margin-bottom: 12px;
  }
</style>
