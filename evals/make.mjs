#!/usr/bin/env node
// The eval sets of the KI-Vorschläge, generated: the same run writes the same
// files. Synthetic throughout: no customer's data, no person's.
//
//   node evals/make.mjs            fragen, bauarten, dialekte (committed)
//   node evals/make.mjs --plates   typenschilder: the cases and their photos, rendered with
//                                  the desk's Playwright (the photos stay out of git)
//
// Every case is one JSON line: {id, needle, input, reference}. The reference is the answer a
// model should give, in the shape the model answers; `needle` is what the reference
// stand-in finds the case by in the prompt (`NAMEPLATE_MODEL=reference:evals`).

import { mkdirSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));

/** mulberry32: a small, fixed generator, so a run is reproducible. */
function random(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
const rnd = random(20261102);
const pick = (xs) => xs[Math.floor(rnd() * xs.length)];
const int = (lo, hi) => lo + Math.floor(rnd() * (hi - lo + 1));
const digits = (n) => Array.from({ length: n }, () => int(0, 9)).join("");

function write(set, cases) {
  mkdirSync(join(here, set), { recursive: true });
  writeFileSync(join(here, set, "cases.jsonl"), cases.map((c) => JSON.stringify(c)).join("\n") + "\n");
  console.log(`${set}: ${cases.length} Fälle`);
}

// ── Fragen: a question in German → the query (gate: 90 % equal) ─────────────────────────

const MAKERS = [
  ["EMH", "EMH"],
  ["ITR", "Itron"],
  ["LGZ", "Landis+Gyr"],
  ["ELS", "Elster"],
  ["KAM", "Kamstrup"],
  ["ZRI", "Zenner"],
];
const NOUNS = [
  ["Stromzähler", "sparte:strom"],
  ["Gaszähler", "sparte:gas"],
  ["Wasserzähler", "sparte:wasser"],
  ["Wärmezähler", "sparte:wärme"],
  ["Wasser- und Wärmezähler", "sparte:wasser,wärme"],
  ["Strom- oder Gaszähler", "sparte:strom,gas"],
  ["Ferraris-Zähler", "zeile:6.1"],
  ["elektronische Stromzähler", "zeile:6.3"],
  ["Smart-Meter-Gateways", "zeile:6.8"],
  ["Balgengaszähler bis 10 m³/h", "zeile:5.6.2"],
  ["Kaltwasserzähler", "zeile:5.5.1"],
  ["Geräte", null],
];
const CONDITIONS = {
  frist: () =>
    pick([
      () => {
        const y = int(2026, 2034);
        return [`deren Frist ${y} endet`, `frist:${y}`];
      },
      () => {
        const y = int(2026, 2030);
        return [`die bis Ende ${y} ablaufen`, `frist:..${y}`];
      },
      () => {
        const a = int(2026, 2030);
        const b = a + int(1, 3);
        return [`mit Frist zwischen ${a} und ${b}`, `frist:${a}..${b}`];
      },
      () => {
        const n = pick([3, 6, 12, 18, 24]);
        return [`deren Frist in den nächsten ${n} Monaten endet`, `frist:${n}m`];
      },
      () => [`ohne Eichfrist`, `frist:keine`],
    ])(),
  status: () =>
    pick([
      ["die abgelaufen sind", "status:abgelaufen"],
      ["die bald ablaufen", "status:läuft-ab"],
      ["mit gültiger Eichung", "status:gültig"],
      ["die vorzeitig getauscht werden müssen", "status:vorzeitig"],
    ]),
  ist: () =>
    pick([
      ["im Lager", "ist:lager"],
      ["die eingebaut sind", "ist:eingebaut"],
    ]),
  hersteller: () =>
    pick([
      () => {
        const [f, n] = pick(MAKERS);
        return [`von ${n}`, `hersteller:${f}`];
      },
      () => {
        const [f, n] = pick(MAKERS);
        return [`nicht von ${n}`, `-hersteller:${f}`];
      },
      () => {
        const [[f1, n1], [f2, n2]] = [pick(MAKERS), pick(MAKERS)];
        return f1 === f2 ? [`von ${n1}`, `hersteller:${f1}`] : [`von ${n1} oder ${n2}`, `hersteller:${f1},${f2}`];
      },
    ])(),
  plan: () =>
    pick([
      ["ohne Plan", "plan:nein"],
      ["die schon verplant sind", "plan:ja"],
    ]),
  befund: () =>
    pick([
      ["die überfällig sind", "befund:überfällig"],
      ["deren Frist das ERP anders sieht", "befund:erp"],
      ["ohne Grundlage für die Frist", "befund:ohne-grundlage"],
    ]),
};

// The e2e tests and the screenshots ask these: keep them first.
const FIXED_QUESTIONS = [["Gaszähler, deren Frist 2027 endet", "sparte:gas frist:2027"]];

function fragen() {
  const out = new Map(FIXED_QUESTIONS);
  while (out.size < 200) {
    const [noun, nounTerm] = pick(NOUNS);
    const keys = Object.keys(CONDITIONS).filter(() => rnd() < 0.35);
    if (keys.includes("status") && keys.includes("befund")) keys.splice(keys.indexOf("befund"), 1);
    if (nounTerm === null && keys.length === 0) keys.push("frist");
    const parts = keys.map((k) => CONDITIONS[k]());
    const words = parts.map((p) => p[0]);
    // A relative clause takes a comma, a prepositional phrase does not.
    const question = words.reduce((q, w) => `${q}${/^(die|deren) /.test(w) || q !== noun ? ", " : " "}${w}`, noun);
    const query = [nounTerm, ...parts.map((p) => p[1])].filter(Boolean).join(" ");
    if (!out.has(question)) out.set(question, query);
  }
  return [...out].map(([question, query], i) => ({
    id: `fragen-${String(i + 1).padStart(3, "0")}`,
    needle: `Frage: ${question}`,
    input: { question },
    reference: { query },
  }));
}

// ── Bauarten: a type designation → its Anlage 7 row, an exemption or a question ─────────

const din = (medium, flag) => `${medium}${flag}${pick(["00", "01", "02", "03"])}${digits(8)}`;
const FAMILIES = [
  {
    medium: "1", row: "6.3", n: 120,
    makes: [["EMH", ["eHZ-IW", "eHZ-HW", "LZQJ-XC", "ED300L", "mMe4.0"]], ["ITR", ["ACE3000-", "OpenWay 3.HZ-"]], ["LGZ", ["E220-", "E320-", "E350-", "E450-"]], ["ELS", ["AS1440-", "AS3000-"]], ["EBZ", ["DD3-", "DD3 BZ06-"]]],
    approval: () => `DE-${int(10, 22)}-MI003-PTB${digits(3)}`,
    reason: "Elektronischer Elektrizitätszähler.",
  },
  {
    medium: "1", row: "6.1", n: 50,
    makes: [["LGZ", ["Ferraris DZ ", "ZMB "]], ["ISK", ["Ferraris E83", "T31A-"]], ["AEG", ["Ferraris C114-", "D4-"]]],
    approval: () => `${int(20, 24)}.11/${int(70, 99)}.${digits(2)}`,
    reason: "Wechselstromzähler mit Induktionsmesswerk (Ferraris).",
  },
  {
    medium: "7", row: "5.6.2", n: 70,
    makes: [["ELS", ["BK-G4 ", "BK-G6 ", "BK-G2.5 "]], ["ITR", ["Gallus G4 ", "Gallus G6 "]], ["PIP", ["G4 RF1-", "G6 RF1-"]]],
    approval: () => `DE-${int(10, 22)}-MI002-PTB${digits(3)}`,
    reason: "Balgengaszähler bis 10 m³/h (G4/G6).",
  },
  {
    medium: "7", row: "5.6.3", n: 30,
    makes: [["ELS", ["BK-G10 "]], ["ITR", ["Gallus G10 "]]],
    approval: () => `DE-${int(10, 22)}-MI002-PTB${digits(3)}`,
    reason: "Balgengaszähler G10: über 10 bis unter 25 m³/h.",
  },
  {
    medium: "7", row: "5.6.4", n: 30,
    makes: [["ELS", ["BK-G16 ", "BK-G25 ", "RVG G65 "]], ["ITR", ["Delta G40 ", "Delta G100 "]]],
    approval: () => `DE-${int(10, 22)}-MI002-PTB${digits(3)}`,
    reason: "Balgen- oder Drehkolbengaszähler 25 bis 1 600 m³/h.",
  },
  {
    medium: "8", row: "5.5.1", n: 70,
    makes: [["ZRI", ["MTKD-N ", "ETKD-N ", "Modularis "]], ["KAM", ["flowIQ 2200-", "MULTICAL 21-"]], ["SEN", ["620 Q3 ", "iPERL "]], ["HYD", ["Altair V4 ", "Hydrus "]]],
    approval: () => `DE-${int(10, 22)}-MI001-PTB${digits(3)}`,
    reason: "Kaltwasserzähler.",
  },
  {
    medium: "9", row: "5.5.2", n: 25,
    makes: [["ZRI", ["MTW-N ", "ETW-N "]], ["SEN", ["620 WW "]]],
    approval: () => `DE-${int(10, 22)}-MI001-PTB${digits(3)}`,
    reason: "Warmwasserzähler.",
  },
  {
    medium: "6", row: "7.1", n: 50,
    makes: [["KAM", ["MULTICAL 403-", "MULTICAL 603-"]], ["HYD", ["Sharky 775-", "Ultramess C3-"]], ["ZRI", ["zelsius C5-"]]],
    approval: () => `DE-${int(10, 22)}-MI004-PTB${digits(3)}`,
    reason: "Wärmezähler.",
  },
  {
    medium: "E", row: "6.8", n: 25,
    makes: [["EMH", ["CASA 1.1 SMGW-"]], ["PPC", ["SMGW G3-"]], ["THE", ["CONEXA 3.0-"]]],
    approval: () => `BSI-K-TR-${digits(4)}-${int(2019, 2025)}`,
    reason: "Smart-Meter-Gateway: Zeile 6.8, nicht befristet.",
  },
  {
    medium: null, exempt: "Steuerbox: schaltet, misst nicht; kein eichpflichtiges Messgerät.", n: 15,
    makes: [["EMH", ["Steuerbox FNN-"]], ["THE", ["Steuerbox CLS-"]], ["PPC", ["CLS-Box "]]],
    approval: () => null,
  },
  {
    medium: null, exempt: "Kommunikationsmodem: überträgt, misst nicht; kein eichpflichtiges Messgerät.", n: 5,
    makes: [["PPC", ["CLS-Modem LTE-"]], ["THE", ["Router BPL-"]]],
    approval: () => null,
  },
  {
    medium: null, question: "Was misst dieses Gerät? Die Typbezeichnung nennt weder Sparte noch Bauform.", n: 10,
    makes: [["EMH", ["Typ "]], ["ITR", ["Modell "]], ["ELS", ["Serie "]]],
    approval: () => null,
  },
];

function bauarten() {
  const out = [];
  const seen = new Set();
  for (const f of FAMILIES) {
    let made = 0;
    while (made < f.n) {
      const [flag, bases] = pick(f.makes);
      const designation = `${pick(bases)}${f.question ? int(1, 99) : `${int(1, 9)}${pick(["A", "B", "C", "D", "E", "K", "L", "M", "P", "S"])}${int(0, 99)}`}`;
      const key = `${flag}|${designation}`;
      if (seen.has(key)) continue;
      seen.add(key);
      made++;
      const devices = int(1, 4000);
      const dins = f.medium ? Array.from({ length: int(1, 3) }, () => din(f.medium, flag)) : [];
      const approval = f.approval();
      out.push({
        flag,
        needle: `Hersteller (FLAG): ${flag}\nTyp: ${designation}\n`,
        input: { flag, designation, approval, dins, devices },
        reference: {
          row: f.row ?? null,
          exempt: f.exempt ?? null,
          question: f.question ?? null,
          reason: f.reason ?? f.exempt ?? f.question,
        },
      });
    }
  }
  // Shuffled, so a perturbed stand-in (each case answered with the next case's reference)
  // answers across families.
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(rnd() * (i + 1));
    [out[i], out[j]] = [out[j], out[i]];
  }
  return out.map(({ flag: _, ...c }, i) => ({ id: `bauarten-${String(i + 1).padStart(3, "0")}`, ...c }));
}

// ── Dialekte: an ERP export → a profile that reads every row (gate: 99 % of rows) ──────

const DEVICES = [
  // flag, maker as ERP systems spell it, designation, row, material code
  ["EMH", ["EMH metering GmbH", "EMH metering", "EMH"], "eHZ-IW8E2A5", "6.3", ["EZ-ELEKTR", "100230", "E3"]],
  ["LGZ", ["Landis+Gyr GmbH", "Landis & Gyr", "L+G"], "E320-AM", "6.3", ["EZ-ELEKTR", "100231", "E3"]],
  ["ITR", ["Itron GmbH", "Itron", "ITRON"], "C114-Ferraris", "6.1", ["EZ-FERRARIS", "100110", "E1"]],
  ["ELS", ["Elster GmbH", "Elster", "ELSTER"], "BK-G4 T", "5.6.2", ["GZ-BALG-G4", "200562", "G2"]],
  ["ZRI", ["ZENNER International", "Zenner", "ZENNER"], "MTKD-N 2.5", "5.5.1", ["WZ-KALT", "300551", "W1"]],
  ["KAM", ["Kamstrup A/S", "Kamstrup", "KAMSTRUP"], "MULTICAL 403", "7.1", ["WMZ", "400710", "H1"]],
];
const DIALECTS = [
  {
    name: "stadtwerk-excel", delimiter: ";", encoding: "utf-8", spelling: 0, code: 0,
    columns: ["Gerätenummer", "Fabrikat", "Typenbezeichnung", "Fabriknummer", "Materialgruppe", "Eichzeichen"],
    needle: "„Typenbezeichnung“",
    row: (d, n, s) => [n, d[1][0], d[2], s, d[4][0], `M${int(14, 25)}`],
    profile: `[file]\ndelimiter = ";"\nencoding = "utf-8"\n\n[fields]\nnumber = "Gerätenummer"\nflag = { column = "Fabrikat", codes = "hersteller" }\ndesignation = "Typenbezeichnung"\nserial = "Fabriknummer"\nrow = { column = "Materialgruppe", codes = "anlage7" }\nmarking = "Eichzeichen"\n`,
  },
  {
    name: "tab-ansi", delimiter: "\t", encoding: "windows-1252", spelling: 1, code: 0,
    columns: ["Zähler-Nr.", "Hersteller-Bez.", "Gerätetyp", "Serien-Nr.", "Geräteklasse", "Eichjahr"],
    needle: "„Hersteller-Bez.“",
    row: (d, n, s) => [n, d[1][1], d[2], s, d[4][0], String(int(2014, 2025))],
    profile: `[file]\ndelimiter = "\\t"\nencoding = "windows-1252"\n\n[fields]\nnumber = "Zähler-Nr."\nflag = { column = "Hersteller-Bez.", codes = "hersteller" }\ndesignation = "Gerätetyp"\nserial = "Serien-Nr."\nrow = { column = "Geräteklasse", codes = "anlage7" }\n`,
  },
  {
    name: "english-comma", delimiter: ",", encoding: "utf-8", spelling: 2, code: 2,
    columns: ["meter_id", "make", "model", "serial_no", "device_class", "install_date"],
    needle: "„device_class“",
    row: (d, n, s) => [n, d[1][2], d[2], s, d[4][2], `20${int(15, 25)}-0${int(1, 9)}-1${int(0, 9)}`],
    profile: `[file]\ndelimiter = ","\nencoding = "utf-8"\n\n[fields]\nnumber = "meter_id"\nflag = { column = "make", codes = "hersteller" }\ndesignation = "model"\nserial = "serial_no"\nrow = { column = "device_class", codes = "anlage7" }\n`,
  },
  {
    name: "pipe-kurz", delimiter: "|", encoding: "utf-8", spelling: null, code: null,
    columns: ["GERAETNR", "HERSTKZ", "BAUREIHE", "SERNR", "ZEILE", "KENNZ"],
    needle: "„HERSTKZ“",
    row: (d, n, s) => [`000000${n}`, d[0], d[2], s, d[3], `M${int(14, 25)}`],
    profile: `[file]\ndelimiter = "|"\nencoding = "utf-8"\n\n[fields]\nnumber = { column = "GERAETNR", trim_zeros = true }\nflag = "HERSTKZ"\ndesignation = "BAUREIHE"\nserial = "SERNR"\nrow = "ZEILE"\nmarking = "KENNZ"\n`,
  },
  {
    name: "materialstamm", delimiter: ";", encoding: "utf-8", spelling: 0, code: 1,
    columns: ["ANLAGE", "MATERIAL", "HERSTELLERNAME", "TYPSCHLUESSEL", "FABRIKNR", "EICHDATUM"],
    needle: "„TYPSCHLUESSEL“",
    row: (d, n, s) => [n, d[4][1], d[1][0], d[2], s, `${int(10, 28)}.0${int(1, 9)}.20${int(15, 25)}`],
    profile: `[file]\ndelimiter = ";"\nencoding = "utf-8"\ndates = ["DD.MM.YYYY"]\n\n[fields]\nnumber = "ANLAGE"\nflag = { column = "HERSTELLERNAME", codes = "hersteller" }\ndesignation = "TYPSCHLUESSEL"\nserial = "FABRIKNR"\nrow = { column = "MATERIAL", codes = "anlage7" }\n`,
  },
];

function toCp1252(text) {
  // Every character of these files is in Latin-1, where windows-1252 agrees.
  return Buffer.from(text, "latin1");
}

function dialekte() {
  const cases = [];
  for (const d of DIALECTS) {
    const lines = [d.columns.join(d.delimiter)];
    for (let i = 0; i < 200; i++) {
      const dev = pick(DEVICES);
      lines.push(d.row(dev, `${int(1, 9)}${digits(7)}`, digits(8)).join(d.delimiter));
    }
    const text = lines.join("\r\n") + "\r\n";
    mkdirSync(join(here, "dialekte"), { recursive: true });
    const file = `${d.name}.csv`;
    writeFileSync(join(here, "dialekte", file), d.encoding === "utf-8" ? text : toCp1252(text));
    const codes = [];
    if (d.spelling !== null) {
      codes.push("[codes.hersteller]");
      for (const dev of DEVICES) codes.push(`${JSON.stringify(dev[1][d.spelling])} = "${dev[0]}"`);
    }
    if (d.code !== null) {
      codes.push("", "[codes.anlage7]");
      for (const dev of DEVICES) codes.push(`${JSON.stringify(dev[4][d.code])} = "${dev[3]}"`);
    }
    const toml = `profile = "nameplate.profile/1"\nname = "${d.name}"\ntitle = "Eval: ${d.name}"\n\n${d.profile}\n${[...new Set(codes)].join("\n")}\n`;
    cases.push({
      id: `dialekte-${d.name}`,
      needle: d.needle,
      input: { file, profile: "standard" },
      reference: { toml, explanations: [] },
    });
  }
  return cases;
}

// ── Typenschilder: a photo of a plate → its fields (gate: 95 % per field) ──────────────

const PLATES = [
  { flag: "EMH", maker: "EMH metering", medium: "1", types: ["eHZ-IW8E2A5", "LZQJ-XC", "ED300L"], kind: "Elektronischer Zähler", mi: "MI003" },
  { flag: "LGZ", maker: "Landis+Gyr", medium: "1", types: ["E320-AM", "E350-B", "E450"], kind: "Elektronischer Zähler", mi: "MI003" },
  { flag: "ELS", maker: "Elster", medium: "7", types: ["BK-G4 T", "BK-G6 M"], kind: "Balgengaszähler", mi: "MI002" },
  { flag: "ZRI", maker: "ZENNER", medium: "8", types: ["MTKD-N 2.5", "ETKD-N"], kind: "Wasserzähler", mi: "MI001" },
  { flag: "KAM", maker: "Kamstrup", medium: "6", types: ["MULTICAL 403", "MULTICAL 603"], kind: "Wärmezähler", mi: "MI004" },
  { flag: "PPC", maker: "Power Plus Communications", medium: "E", types: ["SMGW G3"], kind: "Smart-Meter-Gateway", mi: null },
  { flag: "THE", maker: "Theben", medium: null, types: ["Steuerbox CLS"], kind: "Steuerbox", mi: null },
];

// Musterstadt's G-0011686 (seed 1, Stichtag 02.11.2026) with an older marking than the
// register's M24: what the e2e test and the screenshot compare.
const FIXED_PLATES = [
  {
    input: { maker: "Musterstadt Messtechnik", kind: "Balgengaszähler" },
    reference: { flag: "XMC", designation: "Mustergas BK-G4", serial: "10011686", marking: "M22", approval: null, din: null },
  },
];

function typenschilder() {
  const out = FIXED_PLATES.map((c, i) => {
    const id = `typenschilder-${String(i + 1).padStart(3, "0")}`;
    return { id, input: { image: `img/${id}.png`, ...c.input }, reference: c.reference };
  });
  for (let i = out.length; i < 300; i++) {
    const p = pick(PLATES);
    const serial = digits(8);
    const version = pick(["00", "01", "02"]);
    const din = p.medium ? `${p.medium}${p.flag}${version}${serial}` : null;
    const marking = p.mi ? `M${int(14, 25)}` : null;
    const approval = p.mi ? `DE-${int(10, 22)}-${p.mi}-PTB${digits(3)}` : null;
    const id = `typenschilder-${String(i + 1).padStart(3, "0")}`;
    out.push({
      id,
      input: { image: `img/${id}.png`, maker: p.maker, kind: p.kind },
      reference: { flag: p.flag, designation: pick(p.types), serial, marking, approval, din },
    });
  }
  return out;
}

function plateHtml(c) {
  const r = c.reference;
  const spaced = r.din ? `${r.din[0]} ${r.din.slice(1, 4)} ${r.din.slice(4, 6)} ${r.din.slice(6)}` : "";
  const bars = r.din
    ? [...r.din].map((ch) => `<i style="width:${1 + (ch.charCodeAt(0) % 4)}px"></i>`).join("")
    : "";
  return `<!doctype html><meta charset="utf-8"><style>
    body{margin:0;background:#fff}
    #p{width:440px;padding:18px 22px;background:#e9ebee;border:2px solid #9aa1a9;border-radius:6px;
       font:14px/1.35 Arial,Helvetica,sans-serif;color:#111}
    h1{font-size:20px;margin:0 0 2px} .k{color:#444;font-size:12px}
    .row{display:flex;gap:18px;margin-top:6px} .m{border:1.5px solid #111;padding:0 4px;font-weight:700}
    .bar{display:flex;gap:2px;height:34px;margin-top:10px} .bar i{background:#111;display:block}
    .din{font:16px monospace;letter-spacing:1px}
  </style><div id="p">
    <h1>${c.input.maker}</h1><div class="k">${c.input.kind}</div>
    <div class="row"><span>Typ ${r.designation}</span><span>Nr. ${r.serial}</span></div>
    <div class="row">${r.marking ? `<span class="m">${r.marking}</span>` : ""}${r.approval ? `<span>${r.approval}</span>` : ""}</div>
    ${r.din ? `<div class="bar">${bars}</div><div class="din">${spaced}</div>` : ""}
  </div>`;
}

async function renderPlates(cases) {
  const require = createRequire(join(here, "..", "desk", "package.json"));
  const { chromium } = require("@playwright/test");
  mkdirSync(join(here, "typenschilder", "img"), { recursive: true });
  // The installed Chrome, as the e2e tests use: no browser download.
  const browser = await chromium.launch({ channel: "chrome" });
  const page = await browser.newPage({ deviceScaleFactor: 1 });
  for (const c of cases) {
    await page.setContent(plateHtml(c));
    await page.locator("#p").screenshot({ path: join(here, "typenschilder", c.input.image) });
  }
  await browser.close();
  console.log(`typenschilder: ${cases.length} Fotos gerendert`);
}

write("fragen", fragen());
write("bauarten", bauarten());
write("dialekte", dialekte());
const plates = typenschilder();
write("typenschilder", plates);
if (process.argv.includes("--plates")) await renderPlates(plates);
