<script lang="ts">
  import { ClassroomDeletionSchema, SubjectSchema } from "./models.ts";
  import type { Classroom, ClassroomDeletion, Collaborator, Subject, ErrorHandler } from "./models.ts";
  import { onMount, tick } from "svelte";
  import { api, errorMessage, errorStatus } from "./api.ts";
  import ClassDeletionForm from "./ClassDeletionForm.svelte";
  import { formatDate } from "./retention.ts";

  interface Props {
    classId: string;
    classroom: Classroom | null;
    teachers?: Collaborator[];
    saving?: boolean;
    disabled?: boolean;
    onshare: () => void;
    onerror: ErrorHandler;
    /** Called after the owner deleted the whole class. */
    ondeleted: () => void;
  }
  let {
    classId,
    classroom,
    teachers = [],
    saving = $bindable(false),
    disabled = false,
    onshare,
    onerror,
    ondeleted,
  }: Props = $props();
  let deletion = $state<ClassroomDeletion | null>(null),
    deletionDialog = $state<HTMLDialogElement | undefined>();
  const isOwner = $derived(classroom?.role === "owner");
  async function previewDeletion() {
    if (locked) return;
    saving = true;
    error = "";
    try {
      deletion = await api(ClassroomDeletionSchema, `/classrooms/${classId}/deletion`);
      await tick();
      deletionDialog?.showModal();
    } catch (e) {
      fail(e);
    } finally {
      saving = false;
    }
  }
  function deleted() {
    deletionDialog?.close();
    ondeleted();
  }
  let subjects = $state<Subject[]>([]),
    loading = $state(true),
    error = $state(""),
    notice = $state("");
  let name = $state(""),
    editingId = $state("");
  const locked = $derived(saving || disabled || loading);

  function fail(e: unknown) {
    error = errorMessage(e);
    if (errorStatus(e) === 401) onerror(e);
  }
  onMount(() => {
    let active = true;
    api(SubjectSchema.array(), `/classrooms/${classId}/subjects`)
      .then((data) => {
        if (active) subjects = data;
      })
      .catch((e) => {
        if (active) fail(e);
      })
      .finally(() => {
        if (active) loading = false;
      });
    return () => {
      active = false;
    };
  });
  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (locked) return;
    saving = true;
    error = "";
    notice = "";
    try {
      await api(
        `/classrooms/${classId}/subjects${editingId ? "/" + editingId : ""}`,
        {
          method: editingId ? "PATCH" : "POST",
          body: JSON.stringify({ name }),
        },
      );
      subjects = await api(SubjectSchema.array(), `/classrooms/${classId}/subjects`);
      editingId = "";
      name = "";
      notice = "Fach gespeichert";
    } catch (e) {
      fail(e);
    } finally {
      saving = false;
    }
  }
  async function remove(subject: Subject) {
    if (locked) return;
    saving = true;
    error = "";
    notice = "";
    try {
      await api(`/classrooms/${classId}/subjects/${subject.id}`, {
        method: "DELETE",
      });
      subjects = subjects.filter((s) => s.id !== subject.id);
      if (editingId === subject.id) {
        editingId = "";
        name = "";
      }
      notice = "Fach entfernt";
    } catch (e) {
      fail(e);
    } finally {
      saving = false;
    }
  }
</script>

<section class="page-heading">
  <div>
    <span class="eyebrow">DEINE KLASSE · GUT ORGANISIERT</span>
    <h1>Klasseneinstellungen<span>.</span></h1>
    <p>Fächer und gemeinsame Arbeit an einem Ort.</p>
  </div>
</section>
{#if error}<div class="alert" role="alert">{error}</div>{/if}
{#if notice}<p class="workspace-notice" role="status">✓ {notice}</p>{/if}
<div class="settings-grid">
  <section
    class="workspace-card settings-panel"
    aria-labelledby="subjects-title"
    aria-busy={loading}
  >
    <h2 id="subjects-title">Fächer</h2>
    <p>Diese Fächer stehen für die Hausaufgaben deiner Klasse zur Verfügung.</p>
    <form class="subject-form" onsubmit={save}>
      <label for="subject-name"
        >{editingId ? "Fach umbenennen" : "Fach hinzufügen"}</label
      >
      <div class="inline-actions">
        <input
          id="subject-name"
          bind:value={name}
          maxlength="80"
          required
          placeholder="z. B. Mathematik"
          disabled={locked}
        /><button class="primary" disabled={locked}
          >{editingId ? "Speichern" : "Hinzufügen"}</button
        >
      </div>
      {#if editingId}<button
          class="text-button"
          type="button"
          disabled={locked}
          onclick={() => {
            editingId = "";
            name = "";
          }}>Bearbeitung abbrechen</button
        >{/if}
    </form>
    {#if loading}<p>Fächer werden geladen …</p>{:else if !subjects.length}<div
        class="info-box"
      >
        Noch keine Fächer. Lege das erste Fach an, um Hausaufgaben zu erstellen.
      </div>{/if}
    <ul class="subject-list">
      {#each subjects as subject (subject.id)}
        <li>
          <strong>{subject.name}</strong>
          <div class="inline-actions">
            <button
              class="text-button"
              disabled={locked}
              aria-label={`${subject.name} umbenennen`}
              onclick={() => {
                editingId = subject.id;
                name = subject.name;
              }}>Umbenennen</button
            ><button
              class="text-button danger-text"
              disabled={locked}
              aria-label={`${subject.name} entfernen`}
              onclick={() => remove(subject)}>Entfernen</button
            >
          </div>
        </li>
      {/each}
    </ul>
    <p class="muted">
      Fächer mit bestehenden Hausaufgaben bleiben für den Verlauf erhalten und
      können nur umbenannt werden.
    </p>
  </section>
  <section
    class="workspace-card settings-panel"
    aria-labelledby="class-details-title"
  >
    <h2 id="class-details-title">{classroom?.name}</h2>
    <p>Schuljahr {classroom?.school_year} · {classroom?.student_count} Kinder</p>
    <h3>Gemeinsam arbeiten</h3>
    <p>Teile die Klasse mit anderen Lehrkräften.</p>
    <ul class="subject-list">
      {#each teachers as teacher (teacher.id)}<li>
          <div>
            <strong>{teacher.name}</strong><small
              >{teacher.role === "owner"
                ? "Klassenleitung"
                : "Lehrkraft"}</small
            >
          </div>
        </li>{/each}
    </ul>
    <button class="secondary" disabled={locked} onclick={onshare}
      >Freigaben verwalten</button
    >
    <h3>Aufbewahrung</h3>
    <p>
      {#if classroom?.deletion_on}Diese Klasse wird am {formatDate(classroom.deletion_on)} nach Ablauf der
        Aufbewahrungsfrist automatisch mit allen Daten gelöscht.{:else}Für diese Klasse ist keine automatische Löschung
        geplant.{/if}
    </p>
    {#if isOwner}
      <button class="secondary danger-text" disabled={locked} onclick={previewDeletion}>Klasse löschen …</button>
    {:else}
      <p class="muted">Nur die Klassenleitung kann die Klasse löschen.</p>
    {/if}
  </section>
</div>

<dialog
  class="wide"
  bind:this={deletionDialog}
  aria-labelledby="class-deletion-title"
  oncancel={(e) => {
    if (saving) e.preventDefault();
  }}
  onclose={() => (deletion = null)}
>
  {#if deletion}
    <div class="modal-content">
      <div class="modal-top">
        <span class="eyebrow">KLASSE</span><button
          class="icon-button"
          disabled={saving}
          onclick={() => deletionDialog?.close()}
          aria-label="Schließen">×</button
        >
      </div>
      <h2 id="class-deletion-title">Klasse endgültig löschen?</h2>
      <ClassDeletionForm {deletion} bind:busy={saving} onback={() => deletionDialog?.close()} ondeleted={deleted} />
    </div>
  {/if}
</dialog>
