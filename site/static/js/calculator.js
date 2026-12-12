// „Eichfrist berechnen": the form builds a nameplate.rule/1 request, the module answers
// it, this script draws the answer. Nothing decides here; every date comes from the
// module, the same code as `nameplate rule`. The page writes text only (textContent),
// never markup, and keeps its state in the address so a link reproduces the answer.

const root = document.querySelector(".calculator");
const result = document.getElementById("result");
const card = document.getElementById("card");
const why = document.getElementById("why");
const forms = [...document.querySelectorAll(".forms form")];
const tabs = [...document.querySelectorAll('[role="tab"]')];

// ── The module ────────────────────────────────────────────────────────────────

async function load() {
  const response = fetch(root.dataset.wasm);
  let instance;
  try {
    ({ instance } = await WebAssembly.instantiateStreaming(response, {}));
  } catch {
    const bytes = await (await fetch(root.dataset.wasm)).arrayBuffer();
    ({ instance } = await WebAssembly.instantiate(bytes, {}));
  }
  const { np_alloc, np_free, np_call, memory } = instance.exports;
  const enc = new TextEncoder();
  const dec = new TextDecoder();
  return (request) => {
    const input = enc.encode(request);
    const ptr = np_alloc(input.length);
    new Uint8Array(memory.buffer, ptr, input.length).set(input);
    const packed = np_call(ptr, input.length);
    np_free(ptr, input.length);
    const out = Number(packed >> 32n);
    const len = Number(packed & 0xffffffffn);
    const text = dec.decode(new Uint8Array(memory.buffer, out, len).slice());
    np_free(out, len);
    return text;
  };
}

// ── Small helpers ─────────────────────────────────────────────────────────────

/** An element with attributes and text or element children. */
function h(tag, attrs = {}, ...children) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === false || v == null) continue;
    if (k === "class") el.className = v;
    else el.setAttribute(k, v === true ? "" : v);
  }
  for (const c of children.flat()) {
    if (c == null || c === false) continue;
    el.append(c instanceof Node ? c : document.createTextNode(String(c)));
  }
  return el;
}

// ── Language ──────────────────────────────────────────────────────────────────
// The page's own words come from this table, by <html lang>. What the module answers
// (rule names, quoted law, step texts, labels) stays as delivered: the law is German.

const lang = document.documentElement.lang === "en" ? "en" : "de";
const T = {
  de: {
    wholeNumber: "Eine ganze Zahl, bitte.",
    notAYear: (y) => `„${y}" ist keine Jahreszahl.`,
    endedEarly: (d) => `Vorzeitig beendet am ${d}`,
    usableThrough: (d) => `Verwendbar bis ${d}`,
    timely: "Rechtzeitig beantragt (MessEG § 38)",
    notTimely: "Antrag nicht rechtzeitig (MessEG § 38)",
    typeApproval: "Bauartzulassung",
    eichfristUntil: "Eichfrist bis",
    savable: "Rettbar",
    tooLate: "Zu spät für die Stichprobe",
    notSavable: "Nicht rettbar",
    notSampleable: "Nicht stichprobenfähig",
    lotEnds: "Fristende des Loses",
    bestWindow: "Bestes Fenster",
    applyFrom: "Antrag frühestens",
    plan: "Plan",
    sample: "Stichprobe",
    outsideSpread: "Außerhalb der Spreizung",
    extension: "Verlängerung",
    years: (n) => `${n} ${n === 1 ? "Jahr" : "Jahre"}`,
    replaceLot: "Ersatz des ganzen Loses",
    replaceDays: (n, d) => `${n} Arbeitstage ab ${d}`,
    testsBegin: (y) => `Prüfbeginn ${y}`,
    extendedTo: (d) => `verlängert bis ${d}`,
    lotKicker: (c, n) => `Kategorie ${c} · ${n} Geräte`,
    replaceBy: "Ersatz beginnen spätestens",
    safeStart: "Spätester sicherer Prüfbeginn",
    firstTested: (y) => `erstmals geprüft ${y}`,
    merged: "zusammengefasst",
    notMerged: "nicht zusammengefasst",
    lotNo: (n) => `Los Nr. ${n}`,
    year: (y) => `Jahr ${y}`,
    round: (n) => `${n}. Prüfung`,
    why: "Warum?",
    inferenceTitle: "Beruht auf einer Auslegung, nicht allein auf dem Wortlaut.",
    inference: "Auslegung",
    quoted: (q) => `„${q}"`,
    ruleVersion: "Regelstand",
    seeField: "Eine Angabe passt nicht; siehe das markierte Feld.",
    copied: "Kopiert.",
    copyFailed: "Kopieren nicht möglich; der Link steht in der Adresszeile.",
    loadFailed: "Das Rechenmodul ließ sich nicht laden. Auf der Kommandozeile: nameplate eichfrist 6.3 M19",
  },
  en: {
    wholeNumber: "A whole number, please.",
    notAYear: (y) => `“${y}” is not a year.`,
    endedEarly: (d) => `Ended early on ${d}`,
    usableThrough: (d) => `Usable through ${d}`,
    timely: "Applied for in time (MessEG § 38)",
    notTimely: "Not applied for in time (MessEG § 38)",
    typeApproval: "Type approval",
    eichfristUntil: "Eichfrist until",
    savable: "Savable",
    tooLate: "Too late for sampling",
    notSavable: "Not savable",
    notSampleable: "Not eligible for sampling",
    lotEnds: "Lot's period ends",
    bestWindow: "Best window",
    applyFrom: "Apply no earlier than",
    plan: "Plan",
    sample: "Sample",
    outsideSpread: "Outside the spread",
    extension: "Extension",
    years: (n) => `${n} ${n === 1 ? "year" : "years"}`,
    replaceLot: "Replacing the whole lot",
    replaceDays: (n, d) => `${n} working days from ${d}`,
    testsBegin: (y) => `Tests begin ${y}`,
    extendedTo: (d) => `extended to ${d}`,
    lotKicker: (c, n) => `Category ${c} · ${n} devices`,
    replaceBy: "Start replacement by",
    safeStart: "Latest safe start of tests",
    firstTested: (y) => `first tested ${y}`,
    merged: "merged",
    notMerged: "not merged",
    lotNo: (n) => `lot no. ${n}`,
    year: (y) => `year ${y}`,
    round: (n) => `test round ${n}`,
    why: "Why?",
    inferenceTitle: "Rests on an interpretation, not on the wording alone.",
    inference: "Interpretation",
    quoted: (q) => `“${q}”`,
    ruleVersion: "Rules as of",
    seeField: "An entry does not fit; see the marked field.",
    copied: "Copied.",
    copyFailed: "Copying is not possible; the link is in the address bar.",
    loadFailed: "The calculator module could not be loaded. On the command line: nameplate eichfrist 6.3 M19",
  },
}[lang];

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** „2027-12-31" → „31.12.2027" (de) or "31 Dec 2027" (en). */
const day = (iso) => {
  if (!iso) return "—";
  const [y, m, d] = [iso.slice(0, 4), iso.slice(5, 7), iso.slice(8, 10)];
  return lang === "en" ? `${Number(d)} ${MONTHS[Number(m) - 1]} ${y}` : `${d}.${m}.${y}`;
};
const val = (form, name) => (form.elements[name]?.value ?? "").trim();
const checked = (form, name) => Boolean(form.elements[name]?.checked);
const quote = (s) => (/^[\w.,:-]+$/.test(s) ? s : `"${s.replace(/(["\\$`])/g, "\\$1")}"`);

class Local extends Error {
  constructor(field, message) {
    super(message);
    this.field = field;
  }
}

/** A whole number from a field, or a local refusal on that field. */
function int(form, name, { optional = false } = {}) {
  const raw = val(form, name);
  if (raw === "" && optional) return undefined;
  if (!/^\d{1,6}$/.test(raw)) throw new Local(name, T.wholeNumber);
  return Number(raw);
}

// ── Requests ──────────────────────────────────────────────────────────────────

function eichfristRequest(f) {
  const start = val(f, "start") || f.querySelector('input[name="start"]:checked')?.value || "marking";
  const req = { op: "eichfrist", row: val(f, "row") };
  const cli = ["nameplate", "eichfrist", req.row];
  if (start === "marking") {
    req.start = { marking: val(f, "marking") };
    cli.push(quote(val(f, "marking")));
  } else if (start === "reverified") {
    req.start = {
      reverified: { on: val(f, "on"), previous_last_day: val(f, "previous_last_day"), unused_over_a_year: checked(f, "unused_over_a_year") },
    };
    cli.push("--reverified", val(f, "on"), "--previous-last-day", val(f, "previous_last_day"));
    if (checked(f, "unused_over_a_year")) cli.push("--unused-over-a-year");
  } else {
    req.start = { [start]: val(f, start) };
    cli.push(start === "verified" ? "--verified" : "--placed-on-market", val(f, start));
  }
  if (val(f, "applied")) {
    req.application = { applied: val(f, "applied"), checked: val(f, "checked") || null };
    cli.push("--application", val(f, "applied"));
    if (val(f, "checked")) cli.push("--checked", val(f, "checked"));
  }
  if (val(f, "tests_began") || val(f, "ext_years")) {
    const ext = { tests_began: int(f, "tests_began"), years: int(f, "ext_years") };
    req.extensions = [ext];
    cli.push("--tests-began", ext.tests_began, "--extended", ext.years);
  }
  if (val(f, "early_on")) {
    req.early_end = { on: val(f, "early_on"), ground: Number(val(f, "ground")) };
    cli.push("--early-end", val(f, "early_on"), "--ground", val(f, "ground"));
  }
  return { req, cli };
}

function stichprobeRequest(f) {
  const years = val(f, "years")
    .split(/[\s,;]+/)
    .filter(Boolean)
    .map((y) => {
      if (!/^\d{4}$/.test(y)) throw new Local("years", T.notAYear(y));
      return Number(y);
    });
  const req = {
    op: "stichprobe",
    device: val(f, "device"),
    category: val(f, "category"),
    size: int(f, "size"),
    years,
    period_years: int(f, "period_years"),
    capacity_per_day: int(f, "capacity_per_day"),
    state: val(f, "state"),
    prior_extension_years: int(f, "prior_extension_years", { optional: true }) ?? 0,
    last_day: val(f, "last_day") || null,
    plan: val(f, "plan") || null,
    extension: checked(f, "half") ? "half" : null,
    ptb_lot: checked(f, "ptb_lot"),
    as_of: val(f, "as_of") || null,
  };
  const cli = ["nameplate", "stichprobe", "--device", req.device, "--category", req.category, "--size", req.size,
    "--years", years.join(","), "--period-years", req.period_years, "--capacity-per-day", req.capacity_per_day, "--state", req.state];
  if (req.prior_extension_years) cli.push("--prior-extension-years", req.prior_extension_years);
  if (req.last_day) cli.push("--last-day", req.last_day);
  if (req.plan) cli.push("--plan", req.plan);
  if (req.extension) cli.push("--half");
  if (req.ptb_lot) cli.push("--ptb-lot");
  if (req.as_of) cli.push("--stichtag", req.as_of);
  return { req, cli };
}

function losnummerRequest(f) {
  const value = val(f, "value");
  return { req: { op: "losnummer", value }, cli: ["nameplate", "losnummer", quote(value)] };
}

const builders = { eichfrist: eichfristRequest, stichprobe: stichprobeRequest, losnummer: losnummerRequest };

// A refusal's field (a path in the request) → the input it is about.
const fieldInput = {
  "start.marking": "marking",
  "start.verified": "verified",
  "start.placed_on_market": "placed_on_market",
  "start.reverified.on": "on",
  "start.reverified.previous_last_day": "previous_last_day",
  "start.reverified.unused_over_a_year": "on",
  "application.applied": "applied",
  "application.checked": "checked",
  extensions: "tests_began",
  "extensions.tests_began": "tests_began",
  "extensions.years": "ext_years",
  "extensions.decided": "tests_began",
  "early_end.on": "early_on",
  "early_end.ground": "early_on",
  "period.basis": "row",
  period: "row",
};

// ── Drawing ───────────────────────────────────────────────────────────────────

function plate(kicker, label, mark, key, date, extra = []) {
  return h("figure", { class: "plate" },
    ["", "", "", ""].map(() => h("span", { class: "screw", "aria-hidden": "true" })),
    h("p", { class: "plate-kicker" }, kicker),
    h("p", { class: "plate-label" }, label),
    mark ? h("p", { class: "plate-mark" }, mark) : null,
    h("p", { class: "plate-key" }, key),
    h("p", { class: "plate-date" }, date),
    extra);
}

function stamp(kind, text) {
  return h("p", { class: `stamp ${kind}` }, text);
}

function drawEichfrist(a, f) {
  const e = a.eichfrist;
  const extra = [];
  if (e.ended_early_on) extra.push(stamp("no", T.endedEarly(day(e.ended_early_on))));
  if (e.usable_through && e.usable_through !== e.last_day) extra.push(stamp("warn", T.usableThrough(day(e.usable_through))));
  if (e.timely_application === true) extra.push(stamp("yes", T.timely));
  if (e.timely_application === false) extra.push(stamp("warn", T.notTimely));
  const start = f.querySelector('input[name="start"]:checked')?.value;
  const mark = start === "marking" ? val(f, "marking") : null;
  return plate(`${e.row ? `Anlage 7 Nr. ${e.row}` : T.typeApproval} · ${e.period}`, e.label, mark, T.eichfristUntil, day(e.last_day), extra);
}

const verdicts = {
  savable: ["yes", T.savable],
  "too-late": ["warn", T.tooLate],
  "not-savable": ["no", T.notSavable],
  "not-sampleable": ["no", T.notSampleable],
};

function drawStichprobe(a, f) {
  const s = a.stichprobe;
  const ersatz = s.verdict === "not-savable" || s.verdict === "not-sampleable";
  const [kind, word] = verdicts[s.verdict] ?? ["warn", s.verdict];
  const facts = h("dl", { class: "facts" });
  const fact = (k, v) => v != null && facts.append(h("dt", {}, k), h("dd", {}, v));
  fact(T.lotEnds, day(s.last_day));
  if (s.best_window) fact(T.bestWindow, `${day(s.best_window.from)} – ${day(s.best_window.to)}`);
  fact(T.applyFrom, day(s.window_opens));
  if (s.plan) {
    const st = s.plan.stages.map((x) => `n ${x.n}, Ac ${x.ac}, Re ${x.re}`).join(" · ");
    fact(T.plan, `${s.plan.kind} · ${s.plan.table}, Nr. ${s.plan.row}`);
    fact(T.sample, st);
  }
  if (!s.spread.ok) fact(T.outsideSpread, s.spread.outside.join(", "));
  fact(T.extension, T.years(s.extension_years));
  fact(T.replaceLot, T.replaceDays(s.replacement_days, day(s.replacement_starts)));
  for (const y of s.by_start_year) fact(T.testsBegin(y.year), T.extendedTo(day(y.extended_to)));
  return h("div", {},
    plate(
      T.lotKicker(val(f, "category"), val(f, "size")),
      f.elements.device.selectedOptions[0]?.textContent ?? "",
      null,
      ersatz ? T.replaceBy : T.safeStart,
      day(ersatz ? s.replacement_starts : s.safe_start),
      [stamp(kind, word)],
    ),
    facts,
    h("p", { class: "decision" }, s.decision));
}

function drawLosnummer(a) {
  const l = a.losnummer;
  const pad = (n, w) => String(n % 10 ** w).padStart(w, "0");
  const parts = [
    [l.device, l.device_label],
    [pad(l.first_year, 2), T.firstTested(l.first_year)],
    [l.merged ? "Z" : "0", l.merged ? T.merged : T.notMerged],
    [pad(l.number, 4), T.lotNo(l.number)],
    [pad(l.year, 2), T.year(l.year)],
    [pad(l.round, 2), T.round(l.round)],
  ];
  return h("div", { class: "losnummer" },
    h("ol", { class: "segments" }, parts.map(([v, k]) => h("li", {}, h("span", { class: "seg" }, v), h("span", { class: "seg-key" }, k)))),
    h("p", { class: "summary" }, a.derivation.summary));
}

function drawWhy(derivation) {
  const r = derivation.rule_version;
  return h("section", { class: "why", "aria-labelledby": "why-title" },
    h("h2", { id: "why-title" }, T.why),
    h("ol", { class: "steps" },
      derivation.steps.map((s) =>
        h("li", { class: s.date && s.date === derivation.value ? "step decisive" : "step" },
          h("p", { class: "step-head" },
            h("span", { class: "step-text" }, s.text),
            h("span", { class: "step-result" }, s.result),
            s.inference ? h("span", { class: "badge", title: T.inferenceTitle }, T.inference) : null),
          h("blockquote", {}, h("p", {}, T.quoted(s.quote)), h("footer", {}, s.rule)),
          Object.keys(s.inputs).length
            ? h("p", { class: "inputs" }, Object.entries(s.inputs).map(([k, v]) => h("code", {}, `${k} = ${v}`)))
            : null))),
    h("p", { class: "rule-version" },
      `${T.ruleVersion}: nameplate ${r.nameplate} · metering ${r.metering} · MessEG ${day(r.MessEG)} · MessEV ${day(r.MessEV)} · GM-VA SPV ${day(r["GM-VA SPV"])}`));
}

// ── The loop ──────────────────────────────────────────────────────────────────

let call = null;

function clearErrors(f) {
  for (const p of f.querySelectorAll(".error")) {
    p.hidden = true;
    p.textContent = "";
  }
  for (const i of f.querySelectorAll("[aria-invalid]")) i.removeAttribute("aria-invalid");
}

function showError(f, field, message) {
  const name = fieldInput[field] ?? field;
  const input = f.elements[name];
  const p = input && document.getElementById(`${input.id}-error`);
  if (p) {
    input.setAttribute("aria-invalid", "true");
    input.setAttribute("aria-errormessage", p.id);
    p.textContent = message;
    p.hidden = false;
    card.replaceChildren(h("p", { class: "notice" }, T.seeField));
  } else {
    card.replaceChildren(h("p", { class: "notice no" }, message));
  }
  why.replaceChildren();
}

function activeForm() {
  return forms.find((f) => !f.hidden);
}

function syncVisibility(f) {
  for (const el of f.querySelectorAll("[data-when]")) {
    const [name, value] = el.dataset.when.split("=");
    el.hidden = f.querySelector(`input[name="${name}"]:checked`)?.value !== value;
  }
}

function saveState(f) {
  const q = new URLSearchParams({ op: f.dataset.op });
  for (const el of f.elements) {
    if (!el.name || el.closest("[hidden]")) continue;
    if (el.name === "ground" && !val(f, "early_on")) continue;
    if (el.type === "radio" && !el.checked) continue;
    if (el.type === "checkbox") {
      if (el.checked) q.set(el.name, "1");
      continue;
    }
    if (el.value) q.set(el.name, el.value);
  }
  history.replaceState(null, "", `?${q}`);
}

function restoreState() {
  const q = new URLSearchParams(location.search);
  const f = forms.find((x) => x.dataset.op === q.get("op"));
  if (!f) return;
  select(tabs[forms.indexOf(f)], false);
  for (const [k, v] of q) {
    const el = f.elements[k];
    if (!el) continue;
    if (el instanceof RadioNodeList) for (const r of el) r.checked = r.value === v;
    else if (el.type === "checkbox") el.checked = v === "1";
    else el.value = v;
  }
  if ([...q.keys()].some((k) => f.querySelector(`details [name="${k}"]`))) f.querySelector("details")?.setAttribute("open", "");
}

function run() {
  const f = activeForm();
  syncVisibility(f);
  clearErrors(f);
  saveState(f);
  if (!call) return;
  let built;
  try {
    built = builders[f.dataset.op](f);
  } catch (e) {
    if (e instanceof Local) return showError(f, e.field, e.message);
    throw e;
  }
  const request = JSON.stringify(built.req);
  const text = call(request);
  const a = JSON.parse(text);
  document.getElementById("cli").textContent = built.cli.join(" ");
  document.getElementById("request").textContent = JSON.stringify(built.req, null, 2);
  document.getElementById("answer").textContent = text;
  result.setAttribute("aria-busy", "false");
  if (a.refused) return showError(f, a.refused.field, a.refused.message);
  const draw = { eichfrist: drawEichfrist, stichprobe: drawStichprobe, losnummer: drawLosnummer }[a.op];
  card.replaceChildren(draw(a, f));
  why.replaceChildren(drawWhy(a.derivation));
}

function select(tab, focus = true) {
  for (const t of tabs) {
    const on = t === tab;
    t.setAttribute("aria-selected", String(on));
    t.tabIndex = on ? 0 : -1;
    document.getElementById(t.getAttribute("aria-controls")).hidden = !on;
  }
  if (focus) tab.focus();
}

for (const t of tabs) {
  t.addEventListener("click", () => {
    select(t);
    run();
  });
  t.addEventListener("keydown", (e) => {
    const i = tabs.indexOf(t);
    const next = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: tabs.length - 1 }[e.key];
    if (next == null) return;
    e.preventDefault();
    select(tabs[(next + tabs.length) % tabs.length]);
    run();
  });
}
for (const f of forms) {
  f.addEventListener("input", run);
  f.addEventListener("submit", (e) => e.preventDefault());
}
document.getElementById("copy-link").addEventListener("click", async () => {
  const status = document.getElementById("copied");
  try {
    await navigator.clipboard.writeText(location.href);
    status.textContent = T.copied;
  } catch {
    status.textContent = T.copyFailed;
  }
});

restoreState();
syncVisibility(activeForm());
try {
  call = await load();
  const rows = JSON.parse(call('{"op":"anlage7"}')).anlage7;
  const rowSelect = document.getElementById("row");
  const current = new URLSearchParams(location.search).get("row") ?? rowSelect.value;
  rowSelect.replaceChildren(...rows.map((r) => h("option", { value: r.row }, `${r.row} · ${r.label} · ${r.period}`)));
  rowSelect.value = current;
  run();
} catch (e) {
  result.setAttribute("aria-busy", "false");
  card.replaceChildren(h("p", { class: "notice no" }, T.loadFailed));
  console.error(e);
}
