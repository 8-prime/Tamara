<script lang="ts">
  import {
    AuthStatusSchema,
    BackupStatusSchema,
    CatalogSchema,
    ClassroomSchema,
    IdSchema,
    InvitationResultSchema,
    InvitationSchema,
    LessonSchema,
    LoginResultSchema,
    MeSchema,
    TeacherSchema,
    WorkspaceSchema,
  } from "./models.ts";
  import type {
    LessonContext,
    Assessment,
    Teacher,
    Invitation,
    InvitationResult,
    Classroom,
    Lesson,
    Criterion,
    Workspace,
    BackupStatus,
  } from "./models.ts";
  import { onMount, tick } from "svelte";
  import { api, errorMessage, errorStatus } from "./api.ts";
  import { clearMemory, removeLegacyStorage } from "./conference-store.ts";
  import MyAccount from "./MyAccount.svelte";
  import AdminAccounts from "./AdminAccounts.svelte";
  import DropdownMenu from "./DropdownMenu.svelte";
  import { initials } from "./accounts.ts";
  import ResetPassword from "./ResetPassword.svelte";
  import TwoFactorSettings from "./TwoFactorSettings.svelte";
  import { isSetupRequired } from "./two-factor.ts";
  import Status from "./Status.svelte";
  import Icon from "./Icon.svelte";
  import Attendance from "./Attendance.svelte";
  import Homework from "./Homework.svelte";
  import PupilOverview from "./PupilOverview.svelte";
  import Notes from "./Notes.svelte";
  import ClassSettings from "./ClassSettings.svelte";
  import ParentConferences from "./ParentConferences.svelte";
  import Conferences from "./Conferences.svelte";
  import Teaching from "./Teaching.svelte";
  import Tasks from "./Tasks.svelte";
  import Usage from "./Usage.svelte";
  import Retention from "./Retention.svelte";
  import { retentionNotice } from "./retention.ts";
  import JoinCodes from "./JoinCodes.svelte";
  import { codeFromFragment, codeRequest, newDraft, type CodeDraft } from "./join-codes.ts";
  import SchoolExport from "./SchoolExport.svelte";
  import { readRoute, workspaceUrl, workAreas } from "./navigation.ts";
  import { legalPageFor, legalPages } from "./privacy.ts";
  import LegalPage from "./LegalPage.svelte";
  import LegalLinks from "./LegalLinks.svelte";
  import PrivacyNotices from "./PrivacyNotices.svelte";
  // Legal pages are public and rendered without the sign-in flow.
  const legalPage = legalPageFor(window.location.pathname);
  let feature = $state("dashboard");
  let accountOpen = $state(false), resetToken = $state("");
  function clearAccount() {
    clearMemory(); loadVersion++;
    teacher = null; workspace = null; classrooms = []; catalog = [];
    invitations = []; createdCode = null; classId = ""; periodId = "";
    accountOpen = false; password = ""; email = ""; notice = ""; error = "";
    twoFactorSetup = false; loginChallenge = ""; secondFactorCode = "";
    window.history.replaceState({}, "", "/");
  }
  /** Loads the signed-in teacher; required but missing 2FA blocks the app. */
  async function loadMe() {
    const me = await api(MeSchema, "/auth/me");
    teacher = { id: me.id, name: me.name, email: me.email, is_admin: me.is_admin };
    twoFactorSetup = me.two_factor_setup_required;
  }
  async function refreshTeacher() { await loadMe(); }
  async function adminRoleChanged() {
    await refreshTeacher();
    if (!teacher?.is_admin) navigate("dashboard");
  }

  let routePupil = $state(""),
    routeLesson = $state(""),
    routeDate = $state(""),
    noteContext = $state<LessonContext | null>(null),
    teachingView = $state<{noteLesson: () => Lesson | null | undefined; openQuickNote: () => void} | null>(null);
  let globalSearch = $state("");
  let homeworkTab = $state("open"),
    homeworkSubject = $state("");
  let teacher = $state<Teacher | null>(null),
    twoFactorSetup = $state(false),
    loginChallenge = $state(""),
    secondFactorCode = $state(""),
    booting = $state(true),
    authMode = $state("login"),
    setupRequired = $state(false),
    registrationToken = $state(""),
    privacyAccepted = $state(false);
  let invitations = $state<Invitation[]>([]),
    createdCode = $state<InvitationResult | null>(null),
    codeDraft = $state<CodeDraft>(newDraft(Math.floor(Date.now() / 1000)));
  let backupCreated = $state(false),
    backupStatus = $state<BackupStatus | null>(null);
  let schoolExportOpen = $state(false);
  let email = $state(""),
    password = $state(""),
    accountName = $state("");
  let error = $state(""),
    notice = $state(""),
    busy = $state(false),
    loading = $state(false),
    saving = $state(false);
  let classrooms = $state<Classroom[]>([]),
    classId = $state(""),
    catalog = $state<Criterion[]>([]),
    workspace = $state<Workspace | null>(null);
  let periodId = $state(""),
    studentId = $state(""),
    mode = $state("student");
  let section = $state(""),
    level = $state("all"),
    schoolGrade = $state("all"),
    search = $state(""),
    rosterSearch = $state("");
  let criterionId = $state(""),
    selected = $state<Set<string>>(new Set()),
    matrixPage = $state(0),
    exportingZip = $state(false);
  let modal = $state(""),
    dialog = $state<HTMLDialogElement | undefined>(),
    fieldName = $state(""),
    fieldYear = $state("2026/27"),
    fieldNames = $state(""),
    fieldSource = $state(""),
    fieldEmail = $state(""),
    targetId = $state("");
  let loadVersion = 0;
  let notesView = $state<{openNew: () => Promise<void>} | null>(null);
  const modes = [
    { id: "student", label: "Einzelkind", icon: "◉" },
    { id: "class", label: "Klassenübersicht", icon: "▦" },
    { id: "criterion", label: "Nach Kompetenz", icon: "☷" },
  ];
  const levels = [
    "Basis",
    ...Array.from({ length: 10 }, (_, i) => String(i + 1).padStart(2, "0")),
  ];
  const gradeRanges = [
    { id: "1", first: 1, last: 4, target: "03" },
    { id: "2", first: 3, last: 6, target: "05" },
    { id: "3", first: 5, last: 8, target: "07" },
    { id: "4", first: 7, last: 10, target: "09" },
  ];
  const gradeRange = $derived(gradeRanges.find((g) => g.id === schoolGrade));
  const relevantLevels = $derived(
    gradeRange
      ? levels.filter(
          (l) =>
            l !== "Basis" &&
            Number(l) >= gradeRange.first &&
            Number(l) <= gradeRange.last,
        )
      : levels,
  );
  const currentClass = $derived(classrooms.find((c) => c.id === classId));
  const currentArea = $derived(workAreas.find((area) => area.id === feature));
  const students = $derived(workspace?.students || []),
    periods = $derived(workspace?.periods || []);
  const currentPeriod = $derived(periods.find((p) => p.id === periodId)),
    currentStudent = $derived(students.find((s) => s.id === studentId));
  const sections = $derived([...new Set(catalog.map((c) => c.section))]);
  const domains = $derived([...new Set(catalog.map((c) => c.domain))]);
  const sectionInfo = $derived(catalog.find((c) => c.section === section));
  const filtered = $derived(
    catalog.filter(
      (c) =>
        (!section || c.section === section) &&
        relevantLevels.includes(c.level) &&
        (level === "all" || c.level === level) &&
        (!search ||
          c.label
            .toLocaleLowerCase("de")
            .includes(search.toLocaleLowerCase("de"))),
    ),
  );
  const visibleStudents = $derived(
    students.filter((s) =>
      s.name
        .toLocaleLowerCase("de")
        .includes(rosterSearch.toLocaleLowerCase("de")),
    ),
  );
  const currentCriterion = $derived(
    filtered.find((c) => c.id === criterionId) || filtered[0],
  );
  const grades = $derived.by(() => {
    const m: Record<string, Assessment | undefined> = {};
    for (const a of workspace?.assessments || [])
      m[a.student_id + ":" + a.criterion_id] = a;
    return m;
  });
  const assessedCount = $derived(workspace?.assessments?.length || 0),
    totalCount = $derived(students.length * catalog.length);
  const percentage = $derived(
    totalCount ? Math.round((assessedCount / totalCount) * 100) : 0,
  );
  const grouped = $derived(
    levels
      .map((l) => ({
        level: l,
        band: filtered.find((c) => c.level === l)?.band || "white",
        criteria: filtered.filter((c) => c.level === l),
      }))
      .filter((g) => g.criteria.length),
  );
  const matrixCriteria = $derived(
      filtered.slice(matrixPage * 8, matrixPage * 8 + 8),
    ),
    matrixPages = $derived(Math.max(1, Math.ceil(filtered.length / 8)));
  const editable = $derived(!!periodId && !saving && !loading && !busy);
  function value(s: string, c: string) {
    return grades[s + ":" + c]?.value || null;
  }
  function achievedOn(s: string, c: string) {
    return grades[s + ":" + c]?.achieved_on || null;
  }
  function today() {
    const d = new Date();
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  }
  function countFor(s: string, v: string | null = null) {
    return (workspace?.assessments || []).filter(
      (a) => a.student_id === s && (!v || a.value === v),
    ).length;
  }
  function fail(e: unknown) {
    error = errorMessage(e);
    if (isSetupRequired(e)) {
      twoFactorSetup = true;
      error = "";
    }
    if (errorStatus(e) === 401) {
      clearAccount();
      error = errorMessage(e);
    }
  }
  function resetFilters(resetGrade = true) {
    if (resetGrade) schoolGrade = "all";
    level = "all";
    search = "";
    matrixPage = 0;
    selected = new Set();
  }
  onMount(async () => {
    if (legalPage) {
      booting = false;
      return;
    }
    try {
      const fragment = new URLSearchParams(window.location.hash.slice(1));
      resetToken = fragment.get("reset-password") || "";
      if (resetToken) window.history.replaceState({}, "", window.location.pathname);
      // Join links (/register#code=…) prefill registration; the code never
      // stays in the address bar or history.
      const joinCode = resetToken ? "" : codeFromFragment(window.location.hash);
      if (joinCode || window.location.pathname === "/register") {
        window.history.replaceState({}, "", "/");
        if (joinCode) registrationToken = joinCode;
        authMode = "register";
      }
      await removeLegacyStorage();
      if (resetToken) { clearMemory(); return; }
      const status = await api(AuthStatusSchema, "/auth/status");
      setupRequired = status.setup_required;
      if (setupRequired) authMode = "register";
      await loadMe();
      if (!twoFactorSetup) await initialize();
    } catch (e) {
      if (errorStatus(e) !== 401) error = errorMessage(e);
    } finally {
      booting = false;
    }
  });
  onMount(() => {
    const restore = async () => {
      if (!teacher) return;
      if (
        saving ||
        busy ||
        loading ||
        modal ||
        document.querySelector("dialog[open]")
      ) {
        writeRoute(true);
        return;
      }
      const route = readRoute();
      feature = route.feature;
      routeLesson = route.lesson;
      routeDate = route.date;
      routePupil = route.pupil;
      noteContext = null;
      homeworkTab = route.tab;
      homeworkSubject = route.subject;
      const nextClass = classrooms.some((c) => c.id === route.classId)
        ? route.classId
        : classrooms[0]?.id || "";
      if (nextClass !== classId) await chooseClass(nextClass, false);
      if (routeLesson && feature === "notes") {
        try {
          const lesson = await api(LessonSchema, `/lessons/${routeLesson}`);
          if (lesson.classroom_id === classId) noteContext = lesson;
        } catch (e) {
          fail(e);
        }
      }
      writeRoute(true);
    };
    window.addEventListener("popstate", restore);
    return () => window.removeEventListener("popstate", restore);
  });
  function writeRoute(replace = false) {
    const url = workspaceUrl(
      classId,
      feature,
      homeworkTab,
      homeworkSubject,
      routeLesson,
      routeDate,
      routePupil,
    );
    if (window.location.pathname + window.location.search !== url)
      window.history[replace ? "replaceState" : "pushState"]({}, "", url);
  }
  function navigate(area: string, event: MouseEvent | null = null) {
    if (event) {
      if (
        event.button !== 0 ||
        event.metaKey ||
        event.ctrlKey ||
        event.shiftKey ||
        event.altKey
      )
        return;
      event.preventDefault();
    }
    if (
      saving ||
      busy ||
      loading ||
      (!classId && !workAreas.find((a) => a.id === area)?.global)
    )
      return;
    if (feature !== area) {
      routePupil = "";
      routeLesson = "";
      routeDate = "";
      noteContext = null;
    }
    feature = area;
    error = "";
    notice = "";
    writeRoute();
  }
  async function classDeleted() {
    classId = "";
    workspace = null;
    periodId = "";
    studentId = "";
    feature = "dashboard";
    routePupil = "";
    routeLesson = "";
    routeDate = "";
    await initialize(true);
  }
  async function deletePeriod() {
    const period = currentPeriod;
    if (!period || saving || busy || loading) return;
    if (
      !window.confirm(
        `Den Beurteilungszeitraum „${period.name}“ mit allen Kompetenzbewertungen endgültig löschen? Kopien dieses Zeitraums bleiben erhalten. Das kann nicht rückgängig gemacht werden.`,
      )
    )
      return;
    busy = true;
    error = "";
    try {
      await api(`/classrooms/${classId}/periods/${period.id}`, { method: "DELETE" });
      periodId = "";
      await loadWorkspace("");
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }
  async function refreshClasses() {
    classrooms = await api(ClassroomSchema.array(), "/classrooms");
    if (!classId && classrooms.length) {
      classId = classrooms[0]?.id ?? "";
      await loadWorkspace("");
    }
  }
  async function navigateLesson(area: string, lesson: LessonContext | null = null) {
    if (lesson?.classroom_id && lesson.classroom_id !== classId)
      await chooseClass(lesson.classroom_id, false);
    navigate(area);
    routeLesson = lesson?.id || "";
    routeDate = lesson?.lesson_date || "";
    writeRoute(true);
  }
  function updateLessonRoute(id: string, date: string) {
    routeLesson = id;
    routeDate = date;
    writeRoute(true);
  }
  async function lessonAction(kind: string, lesson: LessonContext | null) {
    await navigateLesson(kind === "note" ? "notes" : "attendance", lesson);
    noteContext = lesson?.id ? lesson : null;
    if (kind === "note") {
      await tick();
      notesView?.openNew();
    }
  }
  async function searchNavigate(result: {classId: string; area: string; pupilName?: string}) {
    globalSearch = "";
    if (result.classId !== classId) await chooseClass(result.classId, false);
    navigate(result.area);
    if (result.area === "students") rosterSearch = result.pupilName || "";
  }
  async function quickNote(event: KeyboardEvent) {
    if (
      event.key.toLowerCase() !== "n" ||
      event.repeat ||
      event.isComposing ||
      event.ctrlKey ||
      event.metaKey ||
      event.altKey ||
      event.shiftKey ||
      !teacher ||
      !classId ||
      saving ||
      busy ||
      loading ||
      modal ||
      document.querySelector("dialog[open]") ||
      (event.target instanceof Element &&
        event.target.closest(
          'input, textarea, select, [contenteditable]:not([contenteditable="false"]), [role="textbox"]',
        ))
    )
      return;
    event.preventDefault();
    if (currentArea?.global) {
      teachingView?.openQuickNote();
      return;
    }
    const context = teachingView?.noteLesson();
    if (context) {
      await lessonAction("note", context);
      return;
    }
    if (!students.length) return;
    navigate("notes");
    await tick();
    notesView?.openNew();
  }
  function homeworkFilters(tab: string, subject: string) {
    homeworkTab = tab;
    homeworkSubject = subject;
    writeRoute(true);
  }
  async function initialize(preferCurrent = false) {
    const [c, cat] = await Promise.all([api(ClassroomSchema.array(), "/classrooms"), api(CatalogSchema, "/criteria")]);
    classrooms = c;
    catalog = cat.criteria;
    section ||= cat.criteria[0]?.section || "";
    if (!preferCurrent) {
      const route = readRoute();
      classId = route.classId;
      feature = route.feature;
      routeLesson = route.lesson;
      routeDate = route.date;
      routePupil = route.pupil;
      homeworkTab = route.tab;
      homeworkSubject = route.subject;
    }
    if (!c.some((x) => x.id === classId)) classId = c[0]?.id || "";
    if (classId) await loadWorkspace();
    if (routeLesson && feature === "notes") {
      try {
        const lesson = await api(LessonSchema, `/lessons/${routeLesson}`);
        if (lesson.classroom_id === classId) noteContext = lesson;
      } catch (e) {
        fail(e);
      }
    }
    writeRoute(true);
  }
  async function authenticate(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    error = "";
    try {
      const result = await api(LoginResultSchema,
        "/auth/" + (authMode === "login" ? "login" : "register"),
        {
          method: "POST",
          body: JSON.stringify({
            email,
            password,
            name: accountName,
            registration_token: registrationToken,
            ...(authMode === "register" ? { privacy_accepted: privacyAccepted } : {}),
          }),
        },
      );
      password = "";
      registrationToken = "";
      privacyAccepted = false;
      setupRequired = false;
      if ("challenge" in result) {
        // Correct password; no session until the second factor is confirmed.
        loginChallenge = result.challenge;
        secondFactorCode = "";
        await tick();
        document.querySelector<HTMLInputElement>("#second-factor-code")?.focus();
        return;
      }
      await signedIn();
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }
  async function signedIn() {
    await loadMe();
    if (!twoFactorSetup) await initialize();
  }
  async function completeLogin(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    error = "";
    try {
      await api(TeacherSchema, "/auth/login/second-factor", {
        method: "POST",
        body: JSON.stringify({ challenge: loginChallenge, code: secondFactorCode.trim() }),
      });
      loginChallenge = "";
      secondFactorCode = "";
      await signedIn();
    } catch (e) {
      error = errorMessage(e);
      // Too many attempts discard the challenge: start again with the password.
      if (errorStatus(e) === 429) loginChallenge = "";
    } finally {
      busy = false;
    }
  }
  async function twoFactorEnabled() {
    twoFactorSetup = false;
    try {
      await initialize();
    } catch (e) {
      fail(e);
    }
  }
  async function signout() {
    if (saving || busy) return;
    busy = true;
    try {
      await api("/auth/logout", { method: "POST" });
      clearAccount();
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }
  async function loadWorkspace(preferred = periodId) {
    if (!classId) return;
    const version = ++loadVersion;
    loading = true;
    error = "";
    selected = new Set();
    try {
      const w = await api(WorkspaceSchema,
        `/classrooms/${classId}/workspace${preferred ? "?period_id=" + preferred : ""}`,
      );
      if (version !== loadVersion) return;
      workspace = w;
      periodId = w.period_id || "";
      if (!w.students.some((s) => s.id === studentId))
        studentId = w.students[0]?.id || "";
    } catch (e) {
      if (version === loadVersion) fail(e);
    } finally {
      if (version === loadVersion) loading = false;
    }
  }
  async function chooseClass(id: string, pushRoute = true) {
    if (saving || busy || loading) return;
    classId = id;
    periodId = "";
    workspace = null;
    studentId = "";
    rosterSearch = "";
    if (pushRoute) {
      routePupil = "";
      homeworkSubject = "";
      routeLesson = "";
      routeDate = "";
      noteContext = null;
    }
    await loadWorkspace("");
    if (pushRoute) writeRoute();
  }
  async function choosePeriod(e: Event & {currentTarget: HTMLSelectElement}) {
    periodId = e.currentTarget.value;
    await loadWorkspace();
  }
  async function save(changes: {student_id: string; criterion_id: string; value: string | null; achieved_on?: string | null}[]) {
    if (!editable || !changes.length || !workspace || !teacher) return;
    changes = changes.map((c) => ({
      ...c,
      achieved_on:
        c.value === "yes"
          ? c.achieved_on || achievedOn(c.student_id, c.criterion_id) || today()
          : null,
    }));
    saving = true;
    error = "";
    notice = "";
    try {
      await api(`/classrooms/${classId}/periods/${periodId}/assessments`, {
        method: "PATCH",
        body: JSON.stringify({ changes }),
      });
      if (!workspace || !teacher) return;
      const updatedBy = teacher.id;
      const keys = new Set(
        changes.map((c) => c.student_id + ":" + c.criterion_id),
      );
      workspace = {
        ...workspace,
        assessments: [
          ...workspace.assessments.filter(
            (a) => !keys.has(a.student_id + ":" + a.criterion_id),
          ),
          ...changes.flatMap((c) => c.value === null ? [] : [{ ...c, value: c.value, achieved_on: c.achieved_on ?? null, updated_by: updatedBy, updated_at: Math.floor(Date.now() / 1000) }]),
        ],
      };
      notice = "Alle Änderungen gespeichert";
    } catch (e) {
      fail(e);
    } finally {
      saving = false;
    }
  }
  function grade(s: string, c: string, v: string | null, date: string | null = null) {
    return save([
      { student_id: s, criterion_id: c, value: v, achieved_on: date },
    ]);
  }
  function toggleSelected(id: string) {
    const next = new Set(selected);
    next.has(id) ? next.delete(id) : next.add(id);
    selected = next;
  }
  async function bulk(v: string | null) {
    if (currentCriterion)
      await save(
        [...selected].map((s) => ({
          student_id: s,
          criterion_id: currentCriterion.id,
          value: v,
        })),
      );
  }
  async function openModal(kind: string) {
    modal = kind;
    error = "";
    fieldName = "";
    fieldNames = "";
    fieldEmail = "";
    fieldSource = "";
    createdCode = null;
    if (kind === "invites") codeDraft = newDraft(Math.floor(Date.now() / 1000));
    backupCreated = false;
    backupStatus = null;
    await tick();
    dialog?.showModal();
    if (kind === "backup") {
      try {
        backupStatus = await api(BackupStatusSchema, "/admin/backups/status");
      } catch (e) {
        fail(e);
      }
    }
    if (kind === "invites") {
      try {
        invitations = await api(InvitationSchema.array(), "/admin/invitations");
      } catch (e) {
        fail(e);
      }
    }
  }
  function closeModal() {
    if (!busy) {
      dialog?.close();
      modal = "";
    }
  }
  async function submitModal(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    error = "";
    try {
      if (modal === "backup") {
        await api("/admin/backups", { method: "POST" });
        backupCreated = true;
        backupStatus = await api(BackupStatusSchema, "/admin/backups/status");
        return;
      }
      if (modal === "invites") {
        const built = codeRequest(codeDraft, Math.floor(Date.now() / 1000));
        if ("error" in built) {
          error = built.error;
          return;
        }
        createdCode = await api(InvitationResultSchema, "/admin/invitations", {
          method: "POST",
          body: JSON.stringify(built.request),
        });
        codeDraft = newDraft(Math.floor(Date.now() / 1000));
        invitations = await api(InvitationSchema.array(), "/admin/invitations");
        busy = false;
        return;
      }
      if (modal === "class") {
        const r = await api(IdSchema, "/classrooms", {
          method: "POST",
          body: JSON.stringify({ name: fieldName, school_year: fieldYear }),
        });
        classId = r.id;
        periodId = "";
        studentId = "";
        workspace = null;
        await initialize(true);
      } else if (modal === "students") {
        await api(`/classrooms/${classId}/students`, {
          method: "POST",
          body: JSON.stringify({
            names: fieldNames
              .split("\n")
              .map((s) => s.trim())
              .filter(Boolean),
          }),
        });
        classrooms = await api(ClassroomSchema.array(), "/classrooms");
        await loadWorkspace();
      } else if (modal === "period") {
        const r = await api(IdSchema, `/classrooms/${classId}/periods`, {
          method: "POST",
          body: JSON.stringify({
            name: fieldName,
            source_period_id: fieldSource || null,
          }),
        });
        periodId = r.id;
        await loadWorkspace();
      } else if (modal === "share") {
        await api(`/classrooms/${classId}/teachers`, {
          method: "POST",
          body: JSON.stringify({ email: fieldEmail }),
        });
        fieldEmail = "";
        await loadWorkspace();
        busy = false;
        return;
      } else if (modal === "rename") {
        await api(`/classrooms/${classId}/students/${targetId}`, {
          method: "PATCH",
          body: JSON.stringify({ name: fieldName }),
        });
        await loadWorkspace();
      } else if (modal === "delete") {
        await api(`/classrooms/${classId}/students/${targetId}`, {
          method: "DELETE",
        });
        classrooms = await api(ClassroomSchema.array(), "/classrooms");
        await loadWorkspace();
      }
      dialog?.close();
      modal = "";
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }
  async function removeTeacher(id: string) {
    busy = true;
    error = "";
    try {
      await api(`/classrooms/${classId}/teachers/${id}`, { method: "DELETE" });
      await loadWorkspace();
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }
  async function revokeInvitation(id: string) {
    busy = true;
    try {
      await api("/admin/invitations/" + id, { method: "DELETE" });
      invitations = await api(InvitationSchema.array(), "/admin/invitations");
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }
  function download(blob: Blob, filename: string) {
    const url = URL.createObjectURL(blob),
      a = document.createElement("a");
    a.href = url;
    a.download = filename;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 30000);
  }
  function filenamePart(name: string) {
    return name.replace(/[\\/:*?"<>|\x00-\x1f]/g, "-").trim() || "Mathematik";
  }
  async function exportZip() {
    if (!periodId || !students.length || !editable) return;
    busy = true;
    exportingZip = true;
    error = "";
    try {
      const r = await fetch(
        `/api/classrooms/${classId}/periods/${periodId}/zip`,
      );
      if (!r.ok) {
        const data: unknown = await r.json();
        const e = data && typeof data === "object" && "error" in data && typeof data.error === "string" ? data.error : "";
        throw new Error(e || "Der ZIP-Export ist fehlgeschlagen.");
      }
      download(
        await r.blob(),
        `Mathematik-${filenamePart(currentClass?.name || "Klasse")}-${filenamePart(currentPeriod?.name || "Zeitraum")}.zip`,
      );
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
      exportingZip = false;
    }
  }
  async function exportPdf() {
    if (!currentStudent || !periodId || saving) return;
    busy = true;
    error = "";
    try {
      const r = await fetch(
        `/api/classrooms/${classId}/periods/${periodId}/students/${studentId}/pdf`,
      );
      if (!r.ok) {
        const data: unknown = await r.json();
        const e = data && typeof data === "object" && "error" in data && typeof data.error === "string" ? data.error : "";
        throw new Error(e || "Der Export ist fehlgeschlagen.");
      }
      download(
        await r.blob(),
        `Mathematik-${filenamePart(currentStudent.name)}-${filenamePart(currentPeriod?.name || "Zeitraum")}.pdf`,
      );
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }
  const profileItems = $derived([
    { label: "Mein Konto", onselect: () => (accountOpen = true) },
    ...(teacher?.is_admin ? [{ label: "Konten verwalten", onselect: () => navigate("accounts") }] : []),
    // New tab: leaving the app would discard unsaved in-memory drafts.
    { label: legalPages.privacy.title, onselect: () => window.open(legalPages.privacy.path, "_blank", "noopener"), separated: true },
    { label: legalPages.imprint.title, onselect: () => window.open(legalPages.imprint.path, "_blank", "noopener") },
    { label: "Abmelden", onselect: signout, separated: true },
  ]);
  const searchResults = $derived(
    globalSearch.trim()
      ? [
          ...classrooms
            .filter((c) =>
              c.name
                .toLocaleLowerCase("de")
                .includes(globalSearch.toLocaleLowerCase("de")),
            )
            .map((c) => ({
              label: `Klasse ${c.name}`,
              area: "students",
              classId: c.id,
            })),
          ...students
            .filter((s) =>
              s.name
                .toLocaleLowerCase("de")
                .includes(globalSearch.toLocaleLowerCase("de")),
            )
            .map((s) => ({
              label: s.name,
              area: "students",
              classId,
              pupilName: s.name,
            })),
          ...workAreas
            .filter(
              (a) =>
                !a.hidden &&
                a.label
                  .toLocaleLowerCase("de")
                  .includes(globalSearch.toLocaleLowerCase("de")),
            )
            .map((a) => ({ label: a.label, area: a.id, classId })),
        ].slice(0, 8)
      : [],
  );
</script>

<svelte:window onkeydown={quickNote} />

{#if legalPage}
  <LegalPage page={legalPage} />
{:else if booting}
  <div class="boot">
    <div class="brand-mark">t<span>✳</span></div>
    <p>Tamara wird geladen …</p>
  </div>
{:else if resetToken}
  <ResetPassword token={resetToken} ondone={() => {resetToken=""; clearAccount(); authMode="login";}} />
{:else if !teacher}
  <main class="auth-layout">
    <section class="auth-story">
      <a class="wordmark" href="/"
        ><span class="brand-mark"><Icon name="leaf" size={29} /></span>Tamara</a
      >
      <div>
        <span class="eyebrow light">MEHR RAUM FÜRS UNTERRICHTEN</span>
        <h1>Jeden kleinen<br />Fortschritt<br /><em>im Blick.</em></h1>
        <p>
          Klassen organisieren. Entwicklung begleiten.<br />Gemeinsam mehr Zeit
          für die Kinder haben.
        </p>
        <div class="story-art" aria-hidden="true">
          <span>1</span><span>2</span><span>3</span><i>✓</i><b
            >Ein Schritt weiter.</b
          >
        </div>
      </div>
      <small>Dein Werkzeug für den Schulalltag.</small>
    </section>
    <section class="auth-form-area">
      {#if loginChallenge}
      <form onsubmit={completeLogin} class="auth-form">
        <span class="eyebrow">ZWEI-FAKTOR-ANMELDUNG</span>
        <h2>Noch ein Schritt.</h2>
        <p>Gib den sechsstelligen Code aus deiner Authenticator-App ein, oder einen deiner Wiederherstellungscodes.</p>
        {#if error}<div class="alert" role="alert">{error}</div>{/if}
        <label
          >Code<input
            id="second-factor-code"
            bind:value={secondFactorCode}
            autocomplete="one-time-code"
            inputmode="text"
            maxlength="32"
            required
            placeholder="123456"
          /></label
        ><button class="primary auth-submit" disabled={busy}>{busy ? "Einen Moment …" : "Bestätigen →"}</button>
        <p class="auth-toggle">
          <button
            type="button"
            class="text-button"
            onclick={() => {
              loginChallenge = "";
              secondFactorCode = "";
              error = "";
            }}>Zurück zur Anmeldung</button
          >
        </p>
      </form>
      {:else}
      <form onsubmit={authenticate} class="auth-form">
        <span class="eyebrow">WILLKOMMEN BEI TAMARA</span>
        <h2>
          {authMode === "login"
            ? "Schön, dass du da bist."
            : "Dein Unterricht. Dein Überblick."}
        </h2>
        <p>
          {authMode === "login"
            ? "Melde dich an und begleite die nächsten Schritte."
            : "Erstelle dein Lehrkraftkonto und lege deine erste Klasse an."}
        </p>
        {#if error}<div class="alert" role="alert">
            {error}
          </div>{/if}{#if authMode === "register"}<label
            >Dein Name<input
              bind:value={accountName}
              autocomplete="name"
              required
              maxlength="120"
              placeholder="Vor- und Nachname"
            /></label
          >{/if}<label
          >E-Mail-Adresse<input
            type="email"
            bind:value={email}
            autocomplete="email"
            required
            placeholder="name@schule.de"
          /></label
        >{#if authMode === "register"}<label
            >{setupRequired ? "Einrichtungscode" : "Registrierungscode"}<input
              bind:value={registrationToken}
              required
              autocomplete="off"
              placeholder={setupRequired
                ? "Code aus dem Server-Terminal"
                : "Code von deiner Administration"}
            /></label
          ><small class="muted"
            >{setupRequired
              ? "Mit dem einmaligen Einrichtungscode erstellst du das erste Administrationskonto."
              : "Für die Registrierung benötigst du einen gültigen Einladungscode."}</small
          >{/if}<label
          >Passwort<input
            type="password"
            bind:value={password}
            autocomplete={authMode === "login"
              ? "current-password"
              : "new-password"}
            required
            minlength={authMode === "register" ? 12 : 1}
            maxlength="256"
            placeholder={authMode === "register"
              ? "Mindestens 12 Zeichen"
              : "Dein Passwort"}
          /></label
        >{#if authMode === "register"}<label class="privacy-consent"
            ><input type="checkbox" bind:checked={privacyAccepted} required /><span
              >Ich habe die <a href={legalPages.privacy.path} target="_blank" rel="noopener"
                >Datenschutzhinweise und Nutzungsbedingungen</a
              > gelesen.</span
            ></label
          >{/if}<button class="primary auth-submit" disabled={busy}
          >{busy
            ? "Einen Moment …"
            : authMode === "login"
              ? "Anmelden →"
              : "Konto erstellen →"}</button
        >
        <p class="auth-toggle">
          {authMode === "login" ? "Noch kein Konto?" : "Schon registriert?"}
          <button
            type="button"
            class="text-button"
            onclick={() => {
              authMode = authMode === "login" ? "register" : "login";
              error = "";
            }}>{authMode === "login" ? "Konto erstellen" : "Anmelden"}</button
          >
        </p>
        <div class="auth-legal"><LegalLinks /></div>
      </form>
      {/if}
    </section>
  </main>
{:else if twoFactorSetup}
  <main class="auth-layout">
    <section class="auth-story">
      <a class="wordmark" href="/"
        ><span class="brand-mark"><Icon name="leaf" size={29} /></span>Tamara</a
      >
      <div>
        <span class="eyebrow light">KONTO SCHÜTZEN</span>
        <h1>Zwei Faktoren.<br /><em>Mehr Schutz.</em></h1>
        <p>Deine Schule verlangt für alle Konten eine Anmeldung mit Passwort und Authenticator-App.</p>
      </div>
      <small>Angemeldet als {teacher.email}</small>
    </section>
    <section class="auth-form-area">
      <div class="auth-form">
        <span class="eyebrow">ZWEI-FAKTOR-ANMELDUNG EINRICHTEN</span>
        <h2>Bevor es weitergeht.</h2>
        {#if error}<div class="alert" role="alert">{error}</div>{/if}
        <TwoFactorSettings email={teacher.email} forced bind:busy onenabled={twoFactorEnabled} />
        <p class="auth-toggle">
          <button type="button" class="text-button" disabled={busy} onclick={signout}>Abmelden</button>
        </p>
      </div>
    </section>
  </main>
{:else}
  <div class="app-shell">
    <aside class="sidebar">
      <a class="wordmark" href="/" onclick={(e) => navigate("dashboard", e)}
        ><span class="brand-mark"><Icon name="leaf" size={29} /></span>Tamara</a
      >
      <div class="class-switcher">
        {#if !currentArea?.global}
          <label class="sidebar-label" for="class-switcher"
            >Klasse für diesen Bereich</label
          >
          <select
            id="class-switcher"
            aria-label="Klasse für diesen Bereich"
            value={classId}
            disabled={saving || busy || loading || !classrooms.length}
            onchange={(e) => chooseClass(e.currentTarget.value)}
          >
            {#if !classrooms.length}<option value="">Noch keine Klasse</option
              >{/if}
            {#each classrooms as c (c.id)}<option value={c.id}
                >{c.name} · {c.school_year}{c.role === "editor"
                  ? " · Geteilt"
                  : ""}</option
              >{/each}
          </select>
        {/if}
        <button
          class="new-class"
          onclick={() => openModal("class")}
          disabled={saving || busy || loading}
          ><Icon name="plus" /> Klasse anlegen</button
        >
      </div>
      <nav aria-label="Arbeitsbereiche" class="feature-nav">
        {#each workAreas.filter((a) => !a.hidden) as area (area.id)}
          <a
            class="nav-item"
            class:active={feature === area.id ||
              (area.id === "performances" && feature === "learning") ||
              (area.id === "students" && feature === "attendance") ||
              (area.id === "tasks" && feature === "homework")}
            class:settings-nav={area.id === "settings"}
            href={workspaceUrl(classId, area.id, homeworkTab, homeworkSubject)}
            aria-current={feature === area.id ? "page" : undefined}
            aria-disabled={saving ||
              busy ||
              loading ||
              (!classId && !area.global)}
            onclick={(e) => navigate(area.id, e)}
          >
            <Icon name={area.icon} size={21} />{area.label}
          </a>
        {/each}
      </nav>
      {#if teacher.is_admin}
        <div class="sidebar-label">ADMINISTRATION</div>
        <a
          class="new-class admin-nav"
          class:active={feature === "accounts"}
          href={workspaceUrl(classId, "accounts")}
          aria-current={feature === "accounts" ? "page" : undefined}
          aria-disabled={saving || loading || busy}
          onclick={(e) => navigate("accounts", e)}><Icon name="users" /> Konten verwalten</a
        >
        <button
          class="new-class admin-nav"
          onclick={() => openModal("invites")}
          disabled={saving || loading || busy}
          ><Icon name="key" /> Registrierungscodes</button
        >
        <button
          class="new-class admin-nav"
          onclick={() => openModal("backup")}
          disabled={saving || loading || busy}
          ><Icon name="backup" /> Datenbank sichern</button
        >
        <button
          class="new-class admin-nav"
          onclick={() => (schoolExportOpen = true)}
          disabled={saving || loading || busy}
          ><Icon name="folder" /> Gesamtexport</button
        >
        <a
          class="new-class admin-nav"
          class:active={feature === "usage"}
          href={workspaceUrl(classId, "usage")}
          aria-current={feature === "usage" ? "page" : undefined}
          aria-disabled={saving || loading || busy}
          onclick={(e) => navigate("usage", e)}
          ><Icon name="chart" /> Nutzungsstatistik</a
        >
        <a
          class="new-class admin-nav"
          class:active={feature === "retention"}
          href={workspaceUrl(classId, "retention")}
          aria-current={feature === "retention" ? "page" : undefined}
          aria-disabled={saving || loading || busy}
          onclick={(e) => navigate("retention", e)}
          ><Icon name="calendar" /> Aufbewahrung</a
        >
      {/if}
      <div class="sidebar-footer">
        <Icon name="leaf" /><span>Mehr Zeit für deine Klasse.</span>
      </div>
      <div class="sidebar-legal"><LegalLinks /></div>
    </aside>
    <main class="main-area">
      <header class="topbar">
        <div class="global-search">
          <Icon name="search" size={20} /><input
            type="search"
            bind:value={globalSearch}
            placeholder="Klasse, Kind oder Bereich suchen …"
            aria-label="Klasse, Kind oder Bereich suchen"
          />
          {#if globalSearch}<div class="search-results">
              {#each searchResults as result}<button
                  onclick={() => searchNavigate(result)}
                  >{result.label}<Icon name="chevron" /></button
                >{:else}<p>Keine passenden Einträge.</p>{/each}
            </div>{/if}
        </div>
        <div class="topbar-right">
          <DropdownMenu
            label="Kontomenü"
            triggerLabel={`Kontomenü für ${teacher.name}`}
            triggerClass="profile-trigger"
            items={profileItems}
            disabled={busy || saving}
          >
            {#snippet trigger()}
              <span class="profile-avatar" aria-hidden="true">{initials(teacher?.name ?? "")}</span>
              <span class="topbar-profile">
                <strong>{teacher?.name}</strong><small
                  >{currentArea?.global
                    ? "Lehrkraft"
                    : currentClass?.school_year || "Lehrkraft"}</small
                >
              </span>
              <Icon name="chevron" size={14} />
            {/snippet}
          </DropdownMenu>
        </div>
      </header>
      <div class="page-content">
        <PrivacyNotices />
        {#if feature !== "dashboard"}<div class="workspace-breadcrumb">
            {feature === "calendar"
              ? "Mein Unterricht"
              : ["accounts", "usage", "retention"].includes(feature)
                ? "Administration"
                : currentClass?.name || "Dein Arbeitsplatz"}<span>›</span
            >{currentArea?.label}
          </div>{/if}
        {#if ["performances", "learning"].includes(feature)}<nav
            class="workspace-tabs"
            aria-label="Leistungen"
          >
            <button
              class:active={feature === "performances"}
              onclick={() => navigate("performances")}
              >Unterrichtsleistungen</button
            ><button
              class:active={feature === "learning"}
              onclick={() => navigate("learning")}>Lernentwicklung</button
            >
          </nav>
        {:else if ["tasks", "homework"].includes(feature)}<nav
            class="workspace-tabs"
            aria-label="Aufgaben"
          >
            <button
              class:active={feature === "tasks"}
              onclick={() => navigate("tasks")}>Klassenaufgaben</button
            ><button
              class:active={feature === "homework"}
              onclick={() => navigate("homework")}>Hausaufgaben</button
            >
          </nav>
        {:else if ["students", "attendance", "settings"].includes(feature)}<nav
            class="workspace-tabs"
            aria-label="Klasse"
          >
            <button
              class:active={feature === "students"}
              onclick={() => navigate("students")}>Kinder</button
            ><button
              class:active={feature === "attendance"}
              onclick={() => navigate("attendance")}>Anwesenheit</button
            ><button
              class:active={feature === "settings"}
              onclick={() => navigate("settings")}>Klasseneinstellungen</button
            >
          </nav>{/if}
        {#if error && !modal}<div class="alert" role="alert">
            {error}<button
              class="text-button"
              onclick={() => (error = "")}
              aria-label="Fehlermeldung schließen">×</button
            >
          </div>{/if}
        {#if !currentArea?.global && currentClass?.deletion_warning && currentClass.deletion_on}<div
            class="info-box retention-banner"
            role="status"
          >
            {retentionNotice(currentClass.deletion_on, new Date().toISOString().slice(0, 10))}
          </div>{/if}
        {#if ["dashboard", "calendar", "performances", "materials"].includes(feature)}
          <Teaching
            bind:this={teachingView}
            view={feature}
            {teacher}
            {classrooms}
            {classId}
            lessonId={routeLesson}
            {routeDate}
            bind:saving
            onaction={lessonAction}
            onnavigate={navigateLesson}
            onroute={updateLessonRoute}
            onclasses={refreshClasses}
            onerror={fail}
          />
        {:else if feature === "parent-conferences"}
          {#key teacher.id}<ParentConferences accountId={teacher.id} onerror={fail} />{/key}
        {:else if feature === "conferences"}
          {#key teacher.id}<Conferences accountId={teacher.id} {classrooms} onerror={fail} />{/key}
        {:else if feature === "accounts"}
          {#if teacher.is_admin}
            <!-- Reloads the list when the administrator edits their own email under "Mein Konto". -->
            {#key `${teacher.id}:${teacher.email}`}<AdminAccounts
                {teacher}
                onownaccount={() => (accountOpen = true)}
                oninvite={() => openModal("invites")}
                onrolechange={adminRoleChanged}
              />{/key}
          {:else}<div class="empty-panel">
              <h2>Kein Zugriff</h2>
              <p>Konten können nur von der Administration verwaltet werden.</p>
            </div>{/if}
        {:else if feature === "retention"}
          {#if teacher.is_admin}<Retention onerror={fail} />{:else}<div class="empty-panel">
              <h2>Kein Zugriff</h2>
              <p>Die Aufbewahrungsübersicht ist nur für die Administration sichtbar.</p>
            </div>{/if}
        {:else if feature === "usage"}
          {#if teacher.is_admin}<Usage onerror={fail} />{:else}<div
              class="empty-panel"
            >
              <h2>Kein Zugriff</h2>
              <p>Die Nutzungsstatistik ist nur für die Administration sichtbar.</p>
            </div>{/if}
        {:else if !classrooms.length}<div class="welcome-empty">
            <span class="large-flower">✳</span><span class="eyebrow"
              >DEIN ERSTER SCHRITT</span
            >
            <h1>Eine Klasse. Viele Möglichkeiten.</h1>
            <p>
              Lege deine Klasse an, füge die Kinder hinzu und<br />halte ihre
              Lernentwicklung an einem Ort fest.
            </p>
            <button class="primary" onclick={() => openModal("class")}
              ><Icon name="plus" /> Erste Klasse anlegen</button
            >
          </div>
        {:else if loading && ["homework", "settings", "students", "notes"].includes(feature)}
          <div class="empty-panel"><p>Klasse wird geladen …</p></div>
        {:else if feature === "tasks"}
          {#key classId}<Tasks
              {classId}
              lessonId={routeLesson}
              bind:saving
              onerror={fail}
            />{/key}
        {:else if feature === "homework"}
          {#key classId}<Homework
              {classId}
              {students}
              tab={homeworkTab}
              subject={homeworkSubject}
              bind:saving
              disabled={busy || !!modal}
              onerror={fail}
              onsettings={() => navigate("settings")}
              onfilters={homeworkFilters}
            />{/key}
        {:else if feature === "settings"}
          {#key classId}<ClassSettings
              {classId}
              classroom={currentClass ?? null}
              teachers={workspace?.teachers || []}
              bind:saving
              disabled={busy || !!modal}
              onerror={fail}
              onshare={() => openModal("share")}
              ondeleted={classDeleted}
            />{/key}
        {:else if feature === "notes"}
          {#key classId}<Notes
              bind:this={notesView}
              {classId}
              {students}
              context={noteContext}
              className={currentClass?.name || ""}
              bind:saving
              disabled={busy || !!modal}
              onerror={fail}
              onstudents={() => navigate("students")}
            />{/key}
        {:else if feature === "students"}
          <section class="page-heading with-actions">
            <div>
              <span class="eyebrow">DEINE KLASSE · ALLE KINDER</span>
              <h1>Kinder<span>.</span></h1>
              <p>
                {students.length} Kinder in {currentClass?.name}. Namen und
                Kinderliste zentral verwalten.
              </p>
            </div>
            <button
              class="primary"
              disabled={saving || busy}
              onclick={() => openModal("students")}
              ><Icon name="plus" /> Kinder hinzufügen</button
            >
          </section>
          {#key classId}<PupilOverview
              {classId}
              {students}
              pupilId={routePupil}
              bind:search={rosterSearch}
              owner={workspace?.role === "owner"}
              disabled={saving || busy}
              onselect={(id) => {
                routePupil = id;
                writeRoute();
              }}
              onrename={async (s) => {
                targetId = s.id;
                await openModal("rename");
                fieldName = s.name;
              }}
              ondelete={(s) => {
                targetId = s.id;
                openModal("delete");
              }}
              onerror={fail}
            />{/key}
        {:else if feature === "attendance"}
          <section class="page-heading">
            <div>
              <span class="eyebrow">DEINE KLASSE · JEDEN TAG IM BLICK</span>
              <h1>Wer ist heute da<span>?</span></h1>
              <p>
                Gehe die Klasse Kind für Kind durch oder bearbeite einen Tag im
                Kalender.
              </p>
            </div>
            <span class="heading-art" aria-hidden="true">✓</span>
          </section>
          {#if loading}
            <div class="empty-panel"><p>Klasse wird geladen …</p></div>
          {:else if !students.length}
            <div class="empty-panel">
              <h3>Wer lernt in deiner Klasse?</h3>
              <p>Füge zuerst die Kinder deiner Klasse hinzu.</p>
              <button class="primary" onclick={() => openModal("students")}
                ><Icon name="plus" /> Kinder hinzufügen</button
              >
            </div>
          {:else}
            {#key classId + routeDate}
              <Attendance
                {classId}
                {students}
                initialDate={routeDate || today()}
                className={currentClass?.name || ""}
                bind:saving
                disabled={busy || !!modal}
                onerror={fail}
              />
            {/key}
          {/if}
        {:else}
          <section class="page-heading">
            <div>
              <span class="eyebrow">LERNENTWICKLUNG · MATHEMATIK</span>
              <h1>Fortschritte sichtbar machen<span>.</span></h1>
              <p>
                Jedes Kind lernt in seinem Tempo. Hier behältst du den
                Überblick.
              </p>
            </div>
            <span class="heading-art" aria-hidden="true">✳</span>
          </section>
          <div class="overview-cards">
            <div class="overview-card">
              <span class="stat-icon green">♧</span>
              <div>
                <span class="stat-number">{students.length}</span><span
                  class="stat-label">Kinder in {currentClass?.name}</span
                >
              </div>
              <button
                class="text-button"
                onclick={() => openModal("students")}
                disabled={saving || loading}
                ><Icon name="plus" /> Hinzufügen</button
              >
            </div>
            <div class="overview-card">
              <span class="stat-icon peach">☷</span>
              <div>
                <span class="stat-number">{catalog.length}</span><span
                  class="stat-label">Kompetenzen · 10 Bereiche</span
                >
              </div>
            </div>
            <div class="overview-card progress-stat">
              <span class="stat-icon lavender">◴</span>
              <div>
                <span class="stat-number">{percentage}<small>%</small></span
                ><span class="stat-label">im aktuellen Zeitraum beurteilt</span>
              </div>
              <div class="mini-progress">
                <i style:width={`${percentage}%`}></i>
              </div>
            </div>
          </div>
          <section class="workspace-card" aria-busy={loading}>
            <div class="workspace-header">
              <div class="workspace-title">
                <span class="book-icon">▤</span>
                <div>
                  <h2>Entwicklungsübersicht</h2>
                  <p>Mathematik · Grundschule Bremen</p>
                </div>
              </div>
              <div class="period-controls">
                <button
                  class="secondary small export-all"
                  onclick={exportZip}
                  disabled={!editable || !students.length}
                  title="Ein PDF pro Kind für den ausgewählten Zeitraum herunterladen"
                  >{exportingZip
                    ? "ZIP wird erstellt …"
                    : "↓ Alle PDFs als ZIP"}</button
                >
                <label class="sr-only" for="period">Beurteilungszeitraum</label
                ><select
                  id="period"
                  value={periodId}
                  onchange={choosePeriod}
                  disabled={saving || loading || busy || !periods.length}
                  >{#if !periods.length}<option value=""
                      >Noch kein Zeitraum</option
                    >{/if}{#each periods as p}<option value={p.id}
                      >{p.name}</option
                    >{/each}</select
                ><button
                  class="icon-button outlined"
                  onclick={() => openModal("period")}
                  title="Zeitraum anlegen oder kopieren"
                  aria-label="Zeitraum anlegen oder kopieren"
                  disabled={saving || loading}><Icon name="plus" /></button
                ><button
                  class="icon-button outlined danger-text"
                  onclick={deletePeriod}
                  title="Zeitraum löschen"
                  aria-label="Ausgewählten Zeitraum löschen"
                  disabled={saving || loading || busy || !currentPeriod}>×</button
                >
              </div>
            </div>
            <div class="workspace-subheader">
              <div
                class="view-tabs"
                role="tablist"
                aria-label="Bearbeitungsansicht"
              >
                {#each modes as m}<button
                    role="tab"
                    aria-selected={mode === m.id}
                    class:active={mode === m.id}
                    onclick={() => {
                      mode = m.id;
                      selected = new Set();
                    }}
                    disabled={saving || loading}
                    ><span>{m.icon}</span>{m.label}</button
                  >{/each}
              </div>
              <div class="save-status" role="status">
                <span class:pending={saving} class="save-dot"></span>{saving
                  ? "Wird gespeichert …"
                  : notice || "Änderungen werden automatisch gespeichert"}
              </div>
            </div>
            {#if loading}<div class="empty-panel">
                <p>Klasse wird geladen …</p>
              </div>
            {:else if !periods.length}<div class="empty-panel">
                <span class="empty-icon">◷</span>
                <h3>Ein neuer Zeitraum, ein klarer Anfang.</h3>
                <p>
                  Lege einen benannten Beurteilungszeitraum an.<br />Später
                  kannst du mit einer Kopie daran anknüpfen.
                </p>
                <button class="primary" onclick={() => openModal("period")}
                  ><Icon name="plus" /> Zeitraum anlegen</button
                >
              </div>
            {:else if !students.length}<div class="empty-panel">
                <span class="empty-icon">♧</span>
                <h3>Wer lernt in deiner Klasse?</h3>
                <p>Füge die Kinder einzeln oder als Namensliste hinzu.</p>
                <button class="primary" onclick={() => openModal("students")}
                  ><Icon name="plus" /> Kinder hinzufügen</button
                >
              </div>
            {:else}
              <div class="filters">
                <label class="filter-section"
                  ><span>Kompetenzbereich</span><select
                    bind:value={section}
                    onchange={() => resetFilters(false)}
                    >{#each domains as domain}<optgroup label={domain}>
                        {#each sections.filter((sec) => catalog.find((c) => c.section === sec)?.domain === domain) as sec}
                          <option value={sec}>{sec}</option>
                        {/each}
                      </optgroup>{/each}</select
                  ></label
                ><label class="filter-grade">
                  <span>Jahrgang · nach PDF S. 3</span>
                  <select
                    bind:value={schoolGrade}
                    onchange={() => {
                      level = "all";
                      matrixPage = 0;
                      selected = new Set();
                    }}
                  >
                    <option value="all">Alle Jahrgänge · Basis–10</option>
                    {#each gradeRanges as g}
                      <option value={g.id}
                        >Jahrgang {g.id} · {String(g.first).padStart(
                          2,
                          "0",
                        )}–{String(g.last).padStart(2, "0")}</option
                      >
                    {/each}
                  </select>
                </label><label class="filter-level"
                  ><span>Entwicklungsstufe</span><select
                    bind:value={level}
                    onchange={() => (matrixPage = 0)}
                    ><option value="all">Alle Stufen</option
                    >{#each relevantLevels as l}<option value={l}
                        >{l === "Basis" ? "Basis" : "Stufe " + l}</option
                      >{/each}</select
                  ></label
                ><label class="search-input"
                  ><span class="sr-only">Kompetenzen durchsuchen</span><span
                    aria-hidden="true">⌕</span
                  ><input
                    placeholder="Kompetenz suchen …"
                    bind:value={search}
                    oninput={() => (matrixPage = 0)}
                  /></label
                >
              </div>
              <div class="pdf-topic" aria-label="Gliederung der PDF-Vorlage">
                <div class="pdf-domain">{sectionInfo?.domain}</div>
                <div class="pdf-section">{section}</div>
                <div class="pdf-subtitle">{sectionInfo?.subtitle}</div>
              </div>
              <div class="pdf-key">
                <span
                  ><i class="band-swatch light"></i><i class="band-swatch dark"
                  ></i>Grau: Zielvorgaben (Regelstandard), wie im PDF</span
                >
                {#if gradeRange}<span class="grade-range-note"
                    >Jahrgang {schoolGrade}: Stufen {String(
                      gradeRange.first,
                    ).padStart(2, "0")}–{String(gradeRange.last).padStart(
                      2,
                      "0",
                    )} · Zielstufe {gradeRange.target}{schoolGrade === "4"
                      ? " (Halbjahr: 08)"
                      : ""}</span
                  >{/if}
                <span
                  >Symbole und Reihenfolge wie in der Vorlage · {filtered.length}
                  Kompetenzen</span
                >
              </div>
              {#if mode === "student"}
                <div class="student-workspace">
                  <aside class="student-list">
                    <div class="roster-heading">
                      <strong>DEINE KLASSE</strong><span>{students.length}</span
                      ><button
                        class="icon-button"
                        title="Kinder verwalten"
                        aria-label="Kinder verwalten"
                        onclick={() => openModal("manage")}
                        disabled={saving}>⚙</button
                      >
                    </div>
                    <label class="roster-search"
                      ><span class="sr-only">Kinder suchen</span><input
                        bind:value={rosterSearch}
                        placeholder="Kind suchen …"
                      /></label
                    >
                    <div class="roster-items">
                      {#each visibleStudents as s, i}<button
                          class="student-item"
                          class:active={studentId === s.id}
                          onclick={() => (studentId = s.id)}
                          disabled={saving}
                          ><span
                            class="avatar"
                            class:peach={i % 3 === 1}
                            class:lavender={i % 3 === 2}
                            >{initials(s.name)}</span
                          ><span
                            ><strong>{s.name}</strong><small
                              >{countFor(s.id)} von {catalog.length} beurteilt</small
                            ></span
                          ><span class="student-chevron">›</span></button
                        >{/each}{#if !visibleStudents.length}<p
                          class="muted inset"
                        >
                          Keine Kinder gefunden.
                        </p>{/if}
                    </div>
                  </aside>
                  <div class="assessment-panel">
                    <div class="student-heading">
                      <div class="student-identity">
                        <span class="avatar big"
                          >{initials(currentStudent?.name || "")}</span
                        >
                        <div>
                          <h3>{currentStudent?.name}</h3>
                          <p>
                            <span class="green-text"
                              >{countFor(studentId, "yes")} erreicht</span
                            >
                            · {countFor(studentId, "no")} noch nicht · {catalog.length -
                              countFor(studentId)} offen
                          </p>
                        </div>
                      </div>
                      <button
                        class="secondary small"
                        onclick={exportPdf}
                        disabled={saving || busy}>↓ PDF exportieren</button
                      >
                    </div>
                    <div class="criteria-scroll">
                      {#each grouped as group}
                        <section
                          class="pdf-level"
                          data-band={group.band}
                          aria-label={group.level === "Basis"
                            ? "Basis"
                            : "Stufe " + group.level}
                        >
                          <div class="level-heading">
                            <span class="level-badge"
                              >{group.level === "Basis"
                                ? "BASIS"
                                : "STUFE " + group.level}</span
                            >
                            {#if group.band !== "white"}<strong
                                >Zielvorgaben (Regelstandard)</strong
                              >{/if}
                            <span class="level-count"
                              >{group.criteria.length} Kompetenzen · PDF S. {group
                                .criteria[0]?.page}</span
                            >
                          </div>
                          {#each group.criteria as c}
                            <div class="criterion-row">
                              <span
                                class="strand-symbol"
                                title="Kompetenzstrang aus der PDF-Vorlage"
                                aria-label={"Kompetenzstrang " + c.symbol}
                                >{c.symbol}</span
                              >
                              <div class="criterion-copy"><p>{c.label}</p></div>
                              <Status
                                value={value(studentId, c.id)}
                                achievedOn={achievedOn(studentId, c.id)}
                                ondate={(date) =>
                                  grade(studentId, c.id, "yes", date)}
                                onchoose={(v) => grade(studentId, c.id, v)}
                                disabled={!editable}
                                label={`${currentStudent?.name}: ${c.label}`}
                              />
                            </div>
                          {/each}
                        </section>
                      {/each}{#if !filtered.length}<div class="empty-panel">
                          <h3>Keine passende Kompetenz</h3>
                          <p>Ändere die Suche oder die Entwicklungsstufe.</p>
                          <button class="secondary" onclick={() => resetFilters()}
                            >Filter zurücksetzen</button
                          >
                        </div>{/if}
                    </div>
                  </div>
                </div>
              {:else if mode === "class"}
                <div class="matrix-heading">
                  <div>
                    <strong>{section}</strong>
                    <p>Wähle die Bewertung direkt in der Tabelle.</p>
                  </div>
                  <button
                    class="secondary small"
                    onclick={() => openModal("manage")}
                    disabled={saving}>Kinder verwalten</button
                  >
                </div>
                <div class="matrix-scroll">
                  <table>
                    <thead
                      ><tr
                        ><th class="sticky-col"
                          >Kind<small>{students.length} Kinder</small></th
                        >{#each matrixCriteria as c}<th data-band={c.band}
                            ><span class="level-badge small-badge"
                              >{c.level === "Basis"
                                ? "BASIS"
                                : "STUFE " + c.level}</span
                            >
                            <p>
                              <span
                                class="strand-symbol"
                                aria-label={"Kompetenzstrang " + c.symbol}
                                >{c.symbol}</span
                              >
                              {c.label}
                            </p>
                            <small
                              >PDF S. {c.page}{c.band !== "white"
                                ? " · Zielvorgaben"
                                : ""}</small
                            ></th
                          >{/each}</tr
                      ></thead
                    ><tbody
                      >{#each students as s}<tr
                          ><th class="sticky-col"
                            ><button
                              class="table-student"
                              onclick={() => {
                                studentId = s.id;
                                mode = "student";
                              }}
                              ><span class="avatar small-avatar"
                                >{initials(s.name)}</span
                              ><strong>{s.name}</strong></button
                            ></th
                          >{#each matrixCriteria as c}<td data-band={c.band}
                              ><Status
                                compact
                                value={value(s.id, c.id)}
                                achievedOn={achievedOn(s.id, c.id)}
                                ondate={(date) =>
                                  grade(s.id, c.id, "yes", date)}
                                onchoose={(v) => grade(s.id, c.id, v)}
                                disabled={!editable}
                                label={`${s.name}: ${c.label}`}
                              /></td
                            >{/each}</tr
                        >{/each}</tbody
                    >
                  </table>
                  {#if !filtered.length}<p class="inset muted">
                      Keine passenden Kompetenzen. Passe die Filter an.
                    </p>{/if}
                </div>
                <div class="pagination">
                  <span
                    >{filtered.length ? matrixPage * 8 + 1 : 0}–{Math.min(
                      (matrixPage + 1) * 8,
                      filtered.length,
                    )} von {filtered.length} Kompetenzen</span
                  >
                  <div>
                    <button
                      class="secondary small"
                      disabled={matrixPage === 0 || saving}
                      onclick={() => matrixPage--}>← Zurück</button
                    ><span>{matrixPage + 1} / {matrixPages}</span><button
                      class="secondary small"
                      disabled={matrixPage >= matrixPages - 1 || saving}
                      onclick={() => matrixPage++}>Weiter →</button
                    >
                  </div>
                </div>
              {:else}
                <div class="criterion-workspace">
                  <aside class="criterion-list">
                    <div class="roster-heading">
                      <strong>KOMPETENZEN</strong><span>{filtered.length}</span>
                    </div>
                    {#each grouped as group}
                      <section
                        class="pdf-level"
                        data-band={group.band}
                        aria-label={group.level === "Basis"
                          ? "Basis"
                          : "Stufe " + group.level}
                      >
                        <div class="level-heading">
                          <span class="level-badge"
                            >{group.level === "Basis"
                              ? "BASIS"
                              : "STUFE " + group.level}</span
                          >
                          {#if group.band !== "white"}<span>Zielvorgaben</span
                            >{/if}
                        </div>
                        {#each group.criteria as c}
                          <button
                            class="criterion-pick"
                            class:active={currentCriterion?.id === c.id}
                            aria-pressed={currentCriterion?.id === c.id}
                            onclick={() => {
                              criterionId = c.id;
                              selected = new Set();
                            }}
                            disabled={saving}
                          >
                            <span
                              class="strand-symbol"
                              aria-label={"Kompetenzstrang " + c.symbol}
                              >{c.symbol}</span
                            >
                            <p>{c.label}</p>
                          </button>
                        {/each}
                      </section>
                    {/each}
                  </aside>
                  <div class="multiselect-panel">
                    {#if currentCriterion}
                      <div
                        class="criterion-context"
                        data-band={currentCriterion.band}
                      >
                        <span
                          class="strand-symbol"
                          aria-label={"Kompetenzstrang " +
                            currentCriterion.symbol}
                          >{currentCriterion.symbol}</span
                        >
                        <span
                          >{currentCriterion.level === "Basis"
                            ? "Basis"
                            : "Stufe " + currentCriterion.level} · PDF S. {currentCriterion.page}</span
                        >
                        {#if currentCriterion.band !== "white"}<strong
                            >Zielvorgaben (Regelstandard)</strong
                          >{/if}
                      </div>
                      <span class="eyebrow"
                        >{currentCriterion.domain} · {currentCriterion.level ===
                        "Basis"
                          ? "Basis"
                          : "Stufe " + currentCriterion.level}</span
                      >
                      <h3>{currentCriterion.label}</h3>
                      <p class="muted">
                        Wähle Kinder aus und beurteile sie gemeinsam.
                      </p>
                      <div class="bulk-controls">
                        <span>{selected.size} ausgewählt</span><button
                          class="text-button"
                          onclick={() =>
                            (selected = new Set(
                              visibleStudents.map((s) => s.id),
                            ))}
                          disabled={saving}>Alle auswählen</button
                        ><button
                          class="text-button"
                          onclick={() => (selected = new Set())}
                          disabled={saving}>Auswahl aufheben</button
                        >
                      </div>
                      <div class="bulk-actions">
                        <button
                          class="primary small"
                          onclick={() => bulk("yes")}
                          disabled={!selected.size || !editable}
                          >✓ Erreicht</button
                        ><button
                          class="secondary small"
                          onclick={() => bulk("no")}
                          disabled={!selected.size || !editable}
                          >× Noch nicht</button
                        ><button
                          class="secondary small"
                          onclick={() => bulk(null)}
                          disabled={!selected.size || !editable}
                          >– Nicht beurteilt</button
                        >
                      </div>
                      <label class="roster-search"
                        ><span class="sr-only"
                          >Kinder für Mehrfachauswahl suchen</span
                        ><input
                          bind:value={rosterSearch}
                          placeholder="Kind suchen …"
                        /></label
                      >
                      <div class="multiselect-roster">
                        {#each visibleStudents as s}<div
                            class="multiselect-row"
                          >
                            <label
                              ><input
                                type="checkbox"
                                checked={selected.has(s.id)}
                                onchange={() => toggleSelected(s.id)}
                                disabled={saving}
                              /><span class="avatar small-avatar"
                                >{initials(s.name)}</span
                              ><strong>{s.name}</strong></label
                            ><Status
                              compact
                              value={value(s.id, currentCriterion.id)}
                              achievedOn={achievedOn(s.id, currentCriterion.id)}
                              ondate={(date) =>
                                grade(s.id, currentCriterion.id, "yes", date)}
                              onchoose={(v) =>
                                grade(s.id, currentCriterion.id, v)}
                              disabled={!editable}
                              label={`${s.name}: ${currentCriterion.label}`}
                            />
                          </div>{/each}
                      </div>{:else}<div class="empty-panel">
                        <h3>Keine passende Kompetenz</h3>
                        <button class="secondary" onclick={() => resetFilters()}
                          >Filter zurücksetzen</button
                        >
                      </div>{/if}
                  </div>
                </div>
              {/if}
              <footer class="workspace-footer">
                <div>
                  <span><i class="legend-dot yes-dot"></i>Erreicht</span><span
                    ><i class="legend-dot no-dot"></i>Noch nicht</span
                  ><span><i class="legend-dot"></i>Nicht beurteilt</span>
                </div>
                <span
                  >✓ Erreicht-Daten werden gespeichert. Im PDF erscheinen die
                  Kreuze.</span
                >
              </footer>
            {/if}
          </section>
          <div class="page-footer">
            <span>Für die kleinen und großen Aha-Momente.</span><span
              >tamara<span class="green-text">.</span></span
            >
          </div>
        {/if}
      </div>
    </main>
  </div>
{/if}

{#if modal}
  <dialog
    aria-labelledby="modal-title"
    bind:this={dialog}
    oncancel={(e) => {
      if (busy) e.preventDefault();
      else modal = "";
    }}
    onclose={() => {
      if (!busy) modal = "";
    }}
  >
    <form onsubmit={submitModal} class="modal-content">
      <div class="modal-top">
        <span class="eyebrow">{currentClass?.name || "DEIN ARBEITSPLATZ"}</span
        ><button
          type="button"
          class="icon-button"
          onclick={closeModal}
          disabled={busy}
          aria-label="Dialog schließen">×</button
        >
      </div>
      <h2 id="modal-title">
        {{
          class: "Eine neue Klasse",
          students: "Kinder hinzufügen",
          period: "Neuer Beurteilungszeitraum",
          share: "Gemeinsam an einer Klasse arbeiten",
          manage: "Kinder verwalten",
          rename: "Name bearbeiten",
          delete: "Kind entfernen?",
          invites: "Registrierungscodes",
          backup: "Datenbank sichern",
        }[modal]}
      </h2>
      {#if error}<div class="alert" role="alert">{error}</div>{/if}
      {#if modal === "backup"}
        {#if backupStatus && !backupStatus.enabled}
          <div class="alert" role="status">
            Datenbanksicherungen sind deaktiviert, bis ein Schlüssel zur
            Verschlüsselung konfiguriert ist. Es werden weder manuelle noch
            nächtliche Sicherungen erstellt. Die Serverbetreuung muss dazu
            TAMARA_BACKUP_RECIPIENTS mit einem öffentlichen age-Schlüssel
            setzen.
          </div>
        {/if}
        <p>
          Erstelle eine Sicherung der gesamten Datenbank. Das Archiv wird
          {backupStatus?.enabled && !backupStatus.encrypted
            ? ""
            : "verschlüsselt und "}privat auf dem Server neben der Datenbank
          gespeichert. Manuelle Sicherungen werden nach
          {backupStatus?.manual_retention_days ?? 30} Tagen automatisch gelöscht.
        </p>
        <p>
          Automatische Sicherungen werden jede Nacht um 02:00 UTC erstellt und
          {backupStatus?.retention_days ?? 7} Tage aufbewahrt. Gelöschte Daten
          bleiben bis zum Ablauf dieser Fristen in den Sicherungen enthalten.
        </p>
        {#if backupStatus}
          <dl class="backup-status">
            <dt>Verschlüsselung</dt>
            <dd>
              {#if backupStatus.encrypted}
                Aktiv (öffentliche Schlüssel: {backupStatus.recipients})
              {:else if backupStatus.enabled}
                <strong>Aus – nur für die lokale Entwicklung</strong>
              {:else}
                Nicht konfiguriert
              {/if}
            </dd>
            <dt>Letzte automatische Sicherung</dt>
            <dd>
              {backupStatus.last_automatic_backup === null
                ? "Noch keine"
                : new Date(
                    backupStatus.last_automatic_backup * 1000,
                  ).toLocaleString("de-DE")}
            </dd>
          </dl>
        {/if}
        {#if backupCreated}
          <div class="info-box" role="status">
            Die Datenbanksicherung wurde erfolgreich auf dem Server erstellt.
          </div>
        {/if}
      {:else if modal === "invites"}<JoinCodes
          bind:draft={codeDraft}
          {invitations}
          created={createdCode}
          {busy}
          onrevoke={revokeInvitation}
        />
      {:else if modal === "class"}<p>
          Ein gemeinsamer Ort für deine Klasse und ihre Lernentwicklung.
        </p>
        <label
          >Klassenname<input
            bind:value={fieldName}
            required
            maxlength="80"
            placeholder="z. B. Klasse 2a"
          /></label
        ><label
          >Schuljahr<input
            bind:value={fieldYear}
            required
            maxlength="40"
            placeholder="2026/27"
          /></label
        >
      {:else if modal === "students"}<p>
          Ein Kind pro Zeile. Du kannst eine ganze Namensliste einfügen.
        </p>
        <label
          >Namen<textarea
            bind:value={fieldNames}
            required
            rows="8"
            placeholder={"Mia Müller\nJonas Schmidt\nAmira Yılmaz"}
          ></textarea></label
        >
      {:else if modal === "period"}<p>
          Beginne leer oder übernimm die Bewertungen eines bestehenden
          Zeitraums. Die Kopie lässt sich unabhängig bearbeiten.
        </p>
        <label
          >Name des Zeitraums<input
            bind:value={fieldName}
            required
            maxlength="120"
            placeholder="z. B. Herbst 2026"
          /></label
        ><label
          >Ausgangsdaten<select bind:value={fieldSource}
            ><option value="">Leer beginnen · alles nicht beurteilt</option
            >{#each periods as p}<option value={p.id}>Kopie von {p.name}</option
              >{/each}</select
          ></label
        >
        <div class="info-box">
          {fieldSource
            ? "„Erreicht“ und „Noch nicht“ werden kopiert. Offene Kompetenzen bleiben offen. Der ursprüngliche Zeitraum bleibt erhalten."
            : "Alle Kompetenzen beginnen mit „Nicht beurteilt“."}
        </div>
      {:else if modal === "share"}<p>
          Freigegebene Lehrkräfte können Kinder, Zeiträume, Bewertungen,
          Anwesenheit, Fächer und Hausaufgaben gemeinsam bearbeiten. Die
          Klassenleitung verwaltet den Zugriff.
        </p>
        <div class="collaborators">
          {#each workspace?.teachers || [] as t}<div class="collaborator">
              <span class="avatar small-avatar">{initials(t.name)}</span>
              <div><strong>{t.name}</strong><small>{t.email}</small></div>
              {#if t.role === "owner"}<span class="role-tag"
                  >Klassenleitung</span
                >{:else if workspace?.role === "owner"}<button
                  type="button"
                  class="text-button danger-text"
                  onclick={() => removeTeacher(t.id)}
                  disabled={busy}>Entfernen</button
                >{:else}<span class="role-tag">Lehrkraft</span>{/if}
            </div>{/each}
        </div>
        {#if workspace?.role === "owner"}<label
            >Registrierte Lehrkraft hinzufügen<input
              type="email"
              bind:value={fieldEmail}
              required
              placeholder="kollegin@schule.de"
            /></label
          ><small class="muted"
            >Die Lehrkraft muss bereits ein eigenes Tamara-Konto haben.</small
          >{/if}
      {:else if modal === "manage"}<p>
          Namensänderungen gelten für alle Zeiträume dieser Klasse.
        </p>
        <div class="manage-roster">
          {#each students as s}<div class="collaborator">
              <span class="avatar small-avatar">{initials(s.name)}</span><strong
                >{s.name}</strong
              ><button
                type="button"
                class="text-button"
                onclick={() => {
                  targetId = s.id;
                  modal = "rename";
                  fieldName = s.name;
                }}>Bearbeiten</button
              >{#if workspace?.role === "owner"}<button
                  type="button"
                  class="text-button danger-text"
                  onclick={() => {
                    targetId = s.id;
                    modal = "delete";
                  }}>Entfernen</button
                >{/if}
            </div>{/each}
        </div>
      {:else if modal === "rename"}<label
          >Name<input bind:value={fieldName} required maxlength="120" /></label
        >
      {:else if modal === "delete"}<p>
          <strong>{students.find((s) => s.id === targetId)?.name}</strong> wird mit
          allen Bewertungen, Notizen, Anwesenheitseinträgen und Hausaufgaben-Abgaben
          dieser Klasse gelöscht. Das kann nicht rückgängig gemacht werden.
        </p>{/if}
      <div class="modal-actions">
        <button
          type="button"
          class="secondary"
          onclick={closeModal}
          disabled={busy}
          >{["manage", "share", "invites", "backup"].includes(modal)
            ? "Schließen"
            : "Abbrechen"}</button
        >{#if modal !== "manage" && !(modal === "backup" && (backupCreated || !backupStatus?.enabled)) && (modal !== "share" || workspace?.role === "owner")}<button
            class:danger={modal === "delete"}
            class="primary"
            disabled={busy}
            >{modal === "backup"
              ? busy
                ? "Sicherung wird erstellt …"
                : "Sicherung erstellen"
              : busy
                ? "Wird gespeichert …"
                : modal === "invites"
                  ? "Code erstellen"
                  : modal === "share"
                    ? "Zugriff freigeben"
                    : modal === "delete"
                      ? "Kind endgültig entfernen"
                      : modal === "period"
                        ? "Zeitraum anlegen"
                        : "Speichern"}</button
          >{/if}
      </div>
    </form>
  </dialog>
{/if}

{#if teacher?.is_admin && schoolExportOpen}<SchoolExport
    email={teacher.email}
    onclose={() => (schoolExportOpen = false)}
  />{/if}

{#if teacher && accountOpen}<MyAccount
    {teacher}
    onchange={(updated) => (teacher = updated)}
    onclose={() => (accountOpen = false)}
    onremoved={clearAccount}
  />{/if}
