<script lang="ts">
  import { api } from "./api.ts";
  import { RetentionOverviewSchema } from "./models.ts";
  import type { ErrorHandler, RetentionEntry, RetentionOverview } from "./models.ts";
  import { daysUntil, formatDate } from "./retention.ts";
  interface Props {
    onerror: ErrorHandler;
  }
  let { onerror }: Props = $props();
  let data = $state<RetentionOverview | null>(null),
    loading = $state(true);
  const today = new Date().toISOString().slice(0, 10);

  async function load() {
    loading = true;
    try {
      data = await api(RetentionOverviewSchema, "/admin/retention");
    } catch (e) {
      onerror(e);
    } finally {
      loading = false;
    }
  }
  function remaining(entry: RetentionEntry) {
    if (!entry.deletion_on) return "";
    const days = daysUntil(entry.deletion_on, today);
    return days <= 0 ? "wird beim nächsten Lauf gelöscht" : `noch ${days} Tage`;
  }
  load();
</script>

<section class="page-heading">
  <div>
    <span class="eyebrow">ADMINISTRATION · SPEICHERBEGRENZUNG</span>
    <h1>Aufbewahrung<span>.</span></h1>
    <p>
      {#if data?.enabled}Klassen werden {data.months} Monate nach Ende ihres Schuljahres (31. Juli) automatisch mit
        allen Daten gelöscht. Lehrkräfte der Klasse sehen {data.warning_days} Tage vorher einen Hinweis.{:else if data}Die
        automatische Löschung ist abgeschaltet (<code>TAMARA_RETENTION_MONTHS=0</code>).{:else}Übersicht wird geladen …{/if}
    </p>
  </div>
</section>

<section class="workspace-card retention" aria-labelledby="retention-upcoming" aria-busy={loading}>
  <h2 id="retention-upcoming">Bald zur Löschung fällig</h2>
  {#if data?.upcoming.length}
    <div class="table-scroll">
      <table>
        <thead><tr><th>Klasse</th><th>Schuljahr</th><th>Klassenleitung</th><th>Kinder</th><th>Löschung am</th></tr></thead>
        <tbody>
          {#each data.upcoming as entry (entry.id)}<tr>
              <td>{entry.name}</td><td>{entry.school_year}</td><td>{entry.owner_name ?? "–"}</td><td
                >{entry.student_count}</td
              ><td>{entry.deletion_on ? formatDate(entry.deletion_on) : ""} <small>{remaining(entry)}</small></td>
            </tr>{/each}
        </tbody>
      </table>
    </div>
  {:else if data}<p class="muted">In den nächsten {data.warning_days} Tagen wird keine Klasse gelöscht.</p>{/if}
</section>

<section class="workspace-card retention" aria-labelledby="retention-unrecognized">
  <h2 id="retention-unrecognized">Schuljahr nicht erkannt</h2>
  <p class="muted">
    Diese Klassen werden nie automatisch gelöscht, weil ihr Schuljahr nicht im Format „2025/26“ angegeben ist. Bitte
    mit der Klassenleitung klären, ob die Daten noch benötigt werden; nur sie kann die Klasse löschen.
  </p>
  {#if data?.unrecognized.length}
    <div class="table-scroll">
      <table>
        <thead><tr><th>Klasse</th><th>Schuljahr</th><th>Klassenleitung</th><th>Kinder</th></tr></thead>
        <tbody>
          {#each data.unrecognized as entry (entry.id)}<tr>
              <td>{entry.name}</td><td>{entry.school_year}</td><td>{entry.owner_name ?? "–"}</td><td
                >{entry.student_count}</td
              >
            </tr>{/each}
        </tbody>
      </table>
    </div>
  {:else if data}<p>Alle Schuljahre wurden erkannt.</p>{/if}
</section>

<style>
  .retention {
    margin-bottom: 18px;
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th,
  td {
    text-align: left;
    padding: 8px 10px;
    border-bottom: 1px solid var(--line, #e5e5e5);
  }
  small {
    display: block;
    opacity: 0.75;
  }
</style>
