<script lang="ts">
  import { onMount, tick } from "svelte";
  import { api, errorMessage } from "./api.ts";
  import { RecoveryCodesSchema, TwoFactorEnrollmentSchema, TwoFactorStatusSchema } from "./models.ts";
  import type { TwoFactorEnrollment, TwoFactorStatus } from "./models.ts";
  import { cleanCode, formatSecret, qrImageSource, recoveryCodesText } from "./two-factor.ts";
  interface Props {
    email: string;
    /** Enrollment is mandatory: no cancel, and continue once codes are saved. */
    forced?: boolean;
    busy?: boolean;
    /** Called after enrollment, once the recovery codes were acknowledged. */
    onenabled?: () => void;
  }
  let { email, forced = false, busy = $bindable(false), onenabled }: Props = $props();
  let root: HTMLElement;
  let status = $state<TwoFactorStatus | null>(null),
    mode = $state<"" | "password" | "scan" | "codes" | "regenerate" | "disable">(""),
    error = $state(""),
    notice = $state(""),
    password = $state(""),
    code = $state(""),
    enrollment = $state<TwoFactorEnrollment | null>(null),
    codes = $state<string[]>([]),
    copied = $state(false),
    enrolledNow = $state(false);

  async function refresh() {
    status = await api(TwoFactorStatusSchema, "/auth/me/two-factor");
  }
  onMount(() => {
    if (forced) void show("password");
    refresh().catch((e) => (error = errorMessage(e)));
  });
  async function show(next: typeof mode) {
    mode = next;
    error = "";
    if (next !== "codes") notice = "";
    password = code = "";
    copied = false;
    await tick();
    root.querySelector<HTMLInputElement>("form input:not([readonly])")?.focus();
  }
  async function run(action: () => Promise<void>) {
    busy = true;
    error = "";
    try {
      await action();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
  function begin(event: SubmitEvent) {
    event.preventDefault();
    return run(async () => {
      enrollment = await api(TwoFactorEnrollmentSchema, "/auth/me/two-factor/enrollment", {
        method: "POST",
        body: JSON.stringify({ password }),
      });
      await show("scan");
    });
  }
  function confirm(event: SubmitEvent) {
    event.preventDefault();
    return run(async () => {
      const result = await api(RecoveryCodesSchema, "/auth/me/two-factor/enrollment/confirm", {
        method: "POST",
        body: JSON.stringify({ code: cleanCode(code) }),
      });
      enrollment = null;
      codes = result.recovery_codes;
      enrolledNow = true;
      await refresh();
      await show("codes");
    });
  }
  function regenerate(event: SubmitEvent) {
    event.preventDefault();
    return run(async () => {
      const result = await api(RecoveryCodesSchema, "/auth/me/two-factor/recovery-codes", {
        method: "POST",
        body: JSON.stringify({ password, code: cleanCode(code) }),
      });
      codes = result.recovery_codes;
      enrolledNow = false;
      await refresh();
      await show("codes");
    });
  }
  function disable(event: SubmitEvent) {
    event.preventDefault();
    return run(async () => {
      await api("/auth/me/two-factor", {
        method: "DELETE",
        body: JSON.stringify({ password, code: code.trim() }),
      });
      await refresh();
      await show("");
      notice = "Die Zwei-Faktor-Anmeldung ist ausgeschaltet.";
    });
  }
  async function copyCodes() {
    try {
      await navigator.clipboard.writeText(codes.join("\n"));
      copied = true;
    } catch {
      error = "Kopieren nicht möglich. Bitte die Codes markieren und manuell kopieren.";
    }
  }
  function downloadCodes() {
    const url = URL.createObjectURL(new Blob([recoveryCodesText(codes, email, new Date())], { type: "text/plain" }));
    const link = document.createElement("a");
    link.href = url;
    link.download = "tamara-wiederherstellungscodes.txt";
    link.click();
    URL.revokeObjectURL(url);
  }
  async function codesSaved() {
    codes = [];
    const finished = enrolledNow;
    enrolledNow = false;
    await show("");
    if (finished) {
      notice = "Die Zwei-Faktor-Anmeldung ist eingeschaltet.";
      onenabled?.();
    }
  }
</script>

<div class="two-factor" bind:this={root}>
  {#if error}<div class="alert" role="alert">{error}</div>{/if}
  {#if notice}<div class="info-box" role="status">{notice}</div>{/if}

  {#if mode === "" && status}
    <div class="summary">
      <div>
        <span>
          {#if status.enabled}<span class="badge on">Aktiv</span>{:else}<span class="badge">Nicht eingerichtet</span>{/if}
          {#if status.required}<span class="badge">Verpflichtend</span>{/if}
        </span>
        <small class="muted">
          {#if status.enabled}
            Bei der Anmeldung fragt Tamara nach einem Code aus deiner Authenticator-App. Noch
            {status.recovery_codes_remaining}
            {status.recovery_codes_remaining === 1 ? "Wiederherstellungscode" : "Wiederherstellungscodes"} übrig.
          {:else}
            Schützt dein Konto mit einem zweiten Faktor aus einer Authenticator-App (TOTP), zusätzlich zum Passwort.
          {/if}
        </small>
      </div>
      {#if !status.enabled}
        <button class="secondary" disabled={busy} onclick={() => show("password")}>Einrichten</button>
      {/if}
    </div>
    {#if status.enabled}
      <div class="actions">
        <button class="secondary" disabled={busy} onclick={() => show("regenerate")}>Neue Wiederherstellungscodes</button>
        {#if !status.required}
          <button class="secondary danger-text" disabled={busy} onclick={() => show("disable")}>Ausschalten …</button>
        {/if}
      </div>
    {/if}
  {:else if mode === "password"}
    <form onsubmit={begin}>
      <p>
        Du brauchst eine Authenticator-App auf deinem Smartphone, z. B. die App deines Passwortmanagers. Bestätige zuerst
        dein Passwort.
      </p>
      <input class="sr-only" type="email" value={email} autocomplete="username" readonly tabindex="-1" aria-hidden="true" />
      <label
        >Aktuelles Passwort<input
          type="password"
          bind:value={password}
          autocomplete="current-password"
          maxlength="256"
          required
        /></label
      >
      <div class="form-actions">
        {#if !forced}<button type="button" class="secondary" disabled={busy} onclick={() => show("")}>Abbrechen</button
          >{/if}<button class="primary" disabled={busy}>Weiter</button>
      </div>
    </form>
  {:else if mode === "scan" && enrollment}
    <form onsubmit={confirm}>
      <p>Scanne den QR-Code mit deiner Authenticator-App und gib dann den angezeigten sechsstelligen Code ein.</p>
      <img class="qr" src={qrImageSource(enrollment.qr_svg)} alt="QR-Code für die Authenticator-App" width="220" height="220" />
      <details>
        <summary>QR-Code lässt sich nicht scannen?</summary>
        <p>Gib diesen Schlüssel in der App manuell ein (Typ „zeitbasiert“, Aussteller „Tamara“):</p>
        <code class="secret">{formatSecret(enrollment.secret)}</code>
      </details>
      <label
        >Code aus der App<input
          bind:value={code}
          inputmode="numeric"
          autocomplete="one-time-code"
          maxlength="7"
          required
        /></label
      >
      <div class="form-actions">
        <button type="button" class="secondary" disabled={busy} onclick={() => show("password")}>Zurück</button><button
          class="primary"
          disabled={busy}>Aktivieren</button
        >
      </div>
    </form>
  {:else if mode === "codes"}
    <div class="codes-step">
      <p>
        <strong>Speichere diese Wiederherstellungscodes jetzt.</strong> Sie werden nur einmal angezeigt. Jeder Code
        funktioniert genau einmal, wenn du keinen Zugriff auf deine Authenticator-App hast. Ältere Codes sind ungültig.
      </p>
      <ol class="codes">
        {#each codes as recovery (recovery)}<li><code>{recovery}</code></li>{/each}
      </ol>
      <div class="form-actions">
        <button class="secondary" onclick={copyCodes}>{copied ? "Kopiert ✓" : "Kopieren"}</button>
        <button class="secondary" onclick={downloadCodes}>Als Datei speichern</button>
        <button class="primary" onclick={codesSaved}>Ich habe die Codes gespeichert</button>
      </div>
    </div>
  {:else if mode === "regenerate" || mode === "disable"}
    <form onsubmit={mode === "regenerate" ? regenerate : disable}>
      <p>
        {mode === "regenerate"
          ? "Neue Codes ersetzen alle bisherigen Wiederherstellungscodes."
          : "Danach genügt wieder das Passwort zur Anmeldung."}
      </p>
      <input class="sr-only" type="email" value={email} autocomplete="username" readonly tabindex="-1" aria-hidden="true" />
      <label
        >Aktuelles Passwort<input
          type="password"
          bind:value={password}
          autocomplete="current-password"
          maxlength="256"
          required
        /></label
      >
      <label
        >{mode === "regenerate" ? "Code aus der App" : "Code aus der App oder Wiederherstellungscode"}<input
          bind:value={code}
          inputmode={mode === "regenerate" ? "numeric" : "text"}
          autocomplete="one-time-code"
          maxlength="32"
          required
        /></label
      >
      <div class="form-actions">
        <button type="button" class="secondary" disabled={busy} onclick={() => show("")}>Abbrechen</button><button
          class="primary"
          class:danger={mode === "disable"}
          disabled={busy}>{mode === "regenerate" ? "Codes erneuern" : "Ausschalten"}</button
        >
      </div>
    </form>
  {/if}
</div>

<style>
  .summary {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
  }
  .summary > div {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .summary small {
    font-size: 12px;
  }
  .badge {
    display: inline-block;
    margin-right: 6px;
    padding: 2px 9px;
    border-radius: 999px;
    background: #eef3f8;
    color: #3d5378;
    font-size: 12px;
    font-weight: 600;
  }
  .badge.on {
    background: var(--pale);
    color: var(--green);
  }
  .actions,
  .form-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 10px;
    margin-top: 14px;
  }
  form label {
    margin-top: 12px;
  }
  p {
    margin: 4px 0 8px;
  }
  .qr {
    display: block;
    margin: 8px auto;
    background: #fff;
    border: 1px solid var(--line);
    border-radius: 8px;
  }
  details {
    margin: 8px 0;
  }
  summary {
    cursor: pointer;
  }
  .secret {
    display: block;
    padding: 8px 10px;
    border-radius: 6px;
    background: #f4f6f9;
    font-size: 15px;
    letter-spacing: 0.5px;
    overflow-wrap: anywhere;
    user-select: all;
  }
  .codes {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 6px 18px;
    margin: 10px 0;
    padding-left: 22px;
  }
  .codes code {
    font-size: 14px;
    user-select: all;
  }
  .info-box,
  .alert {
    margin-bottom: 12px;
  }
</style>
