#!/usr/bin/env node
// Roadmap step 1 of the Open Utility Stack, rehearsed against `just demo`: nameplate plans a
// meter exchange, fieldlink 0.6.0 carries it out, the outcome comes back into the register.
//
//   node scripts/rehearsal.mjs [nameplate] [fieldlink]
//
// 1. subscribes nameplate's hooks listener to fieldlink's work-order events and restarts
//    nameplated with the subscription's key;
// 2. commits a plan of two electricity meters through nameplate's API and waits until both
//    requests are sent; sends one of them a second time, as a repeat after a lost answer;
// 3. plays the field through fieldlink's own routes: call-off, offer taken, Monteur assigned,
//    visit with photos and the new meter's scan, submitted, accepted; the other job cancelled;
// 4. waits for the outcomes and judges: each request arrived once, every line ended
//    completed, failed or cancelled, the new meter stands in the register with its Frist.
//
// Development only: it uses fieldlink's development routes and the demo's public keys.

import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

// The demo's ports, as `just demo` publishes them.
const nameplate = process.argv[2] ?? `http://127.0.0.1:${process.env.NAMEPLATE_DEMO_PORT ?? 8080}`;
const fieldlink = process.argv[3] ?? `http://127.0.0.1:${process.env.FIELDLINK_DEMO_PORT ?? 8090}`;
const compose = fileURLToPath(new URL("../deploy/demo/compose.yaml", import.meta.url));
// fieldlink checks Origin against its public URL, the name it has inside the network.
const origin = "http://fieldlinkd:8090";

const say = (line) => console.log(line);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function call(base, method, path, { token, body, type, headers = {} } = {}) {
  const h = { origin, ...headers };
  if (token) h.authorization = `Bearer ${token}`;
  let payload;
  if (body instanceof Uint8Array) {
    h["content-type"] = type;
    payload = body;
  } else if (body !== undefined) {
    h["content-type"] = "application/json";
    payload = JSON.stringify(body);
  }
  const r = await fetch(base + path, { method, headers: h, body: payload });
  const text = await r.text();
  let json = null;
  try {
    json = text ? JSON.parse(text) : null;
  } catch {}
  if (!r.ok) throw new Error(`${method} ${path}: ${r.status} ${text.slice(0, 600)}`);
  return { status: r.status, json };
}
const np = (method, path, opts) => call(nameplate, method, path, opts).then((r) => r.json);
const fl = (method, path, opts) => call(fieldlink, method, path, opts).then((r) => r.json);

async function until(what, check, seconds = 120) {
  for (let i = 0; i < seconds; i++) {
    const got = await check();
    if (got) return got;
    await sleep(1000);
  }
  throw new Error(`${what}: nach ${seconds} s nicht erreicht.`);
}

const session = async (role, extra = "") =>
  (await fl("GET", `/api/v1/dev/session?role=${role}${extra}`)).token;

// 1 · The way back.
const system = await session("system");
const coordinator = await session("coordinator");
for (const old of (await fl("GET", "/api/v1/subscriptions", { token: coordinator })).items ?? []) {
  if (old.name === "nameplate") await fl("DELETE", `/api/v1/subscriptions/${old.id}`, { token: coordinator });
}
const subscription = await fl("POST", "/api/v1/subscriptions", {
  token: coordinator,
  body: {
    name: "nameplate",
    url: "http://nameplated:8280/hooks/work-request",
    filters: [{ exact: { type: "de.fieldlink.work-order.changed" } }],
  },
});
execFileSync("docker", ["compose", "-f", compose, "up", "-d", "--wait", "--no-deps", "nameplated"], {
  env: { ...process.env, NAMEPLATE_WORK_HOOK_SECRET: subscription.secret },
  stdio: "ignore",
});
await fl("PUT", "/api/v1/dev/clock", { body: { now: new Date().toISOString() } });
say("1 · fieldlink meldet Ergebnisse an nameplate (Abo, Schlüssel, Uhr auf heute).");

// 2 · The plan, sent.
// Two electricity meters due next year at two places, in no plan yet: every run new ones.
const candidates = await np("GET", `/api/v1/devices?q=${encodeURIComponent("sparte:strom frist:2027")}&limit=200`);
const places = [...new Set(candidates.items.filter((d) => d.role === "meter" && !d.planned).map((d) => d.place))];
const scope = `sparte:strom frist:2027 platz:${places.slice(0, 2).join(",")}`;
const month = new Date().toISOString().slice(0, 7);
const draft = await np("POST", "/api/v1/plans", {
  body: { title: `Probe J13 ${new Date().toISOString().slice(0, 16)}`, reason: "turnuswechsel", scope, start: month, capacity: 10 },
});
const plan = await np("POST", `/api/v1/plans/${draft.id}/commit`, { body: { by: "probe" } });
const sent = await until("Aufträge versandt", async () => {
  const work = await np("GET", `/api/v1/plans/${plan.id}/work`);
  const open = work.requests.filter((r) => r.state === "ready");
  return work.requests.length > 0 && open.length === 0 ? work.requests : null;
});
say(`2 · ${plan.number} beschlossen, ${sent.length} Aufträge an fieldlink gesendet:`);
for (const r of sent) say(`    ${r.reference}: ${r.state_label}, Arbeitsauftrag ${r.work_order}`);

// The answer to the first send is lost; the same request goes out again, with its key.
const again = sent[0];
// The very bytes nameplate sends: the document as the database writes it.
const sql = `SELECT document::text FROM work_request WHERE reference = '${again.reference}'`;
const document = execFileSync("docker", [
  "compose", "-f", compose, "exec", "-T", "postgres", "psql", "-U", "postgres", "-d", "nameplate", "-Atc", sql,
]).toString().trim();
const repeat = await call(fieldlink, "POST", "/api/v1/workOrder", {
  token: system,
  body: new TextEncoder().encode(document),
  type: "application/json",
  headers: { "idempotency-key": again.reference },
});
// REF-4: a repeat is 200 with the work order as it is now.
const same = repeat.status === 200 && (repeat.json.work_order?.id ?? repeat.json.id) === again.work_order;
say(`    ${again.reference} noch einmal gesendet: ${same ? "200, derselbe Arbeitsauftrag" : `${repeat.status}, ein anderer!`}.`);

// 3 · The field.
const pkg = (await fl("GET", "/api/v1/packages?state=proposed", { token: coordinator })).items.find(
  (p) => p.plan === plan.number,
);
await fl("POST", `/api/v1/packages/${pkg.id}/call-off`, { token: coordinator, body: {} });
const mail = (await fl("GET", "/api/v1/dev/mail")).items[0];
const text = (await fl("GET", `/api/v1/dev/mail/${mail.id}`)).text;
const offer = text.split(/\s+/).find((w) => w.startsWith(`${origin}/`)).split("/").pop();
await fl("POST", `/api/v1/offers/${offer}/take`, { body: {} });
say(`3 · Paket „${pkg.count} ${pkg.job_type_name}“ an ${pkg.firm_name} vergeben und angenommen.`);

const jobs = (await fl("GET", `/api/v1/jobs?package=${pkg.id}`, { token: coordinator })).items;
const [done, cancelled] = jobs;
const firm = await session("firm");
const monteur = await session("monteur");
const today = new Intl.DateTimeFormat("sv-SE", { timeZone: "Europe/Berlin" }).format(new Date());
await fl("POST", "/api/v1/firm/assignments", {
  token: firm,
  body: { person: "jonas-keller", day: today, jobs: [done.id], street: null },
});
const visit = (await fl("POST", `/api/v1/field/jobs/${done.id}/visit`, { token: monteur, body: {} })).id;
const photo = async (capture, file) => {
  const r = await fetch(`${fieldlink}/api/v1/dev/sample-photos/${file}`);
  const bytes = new Uint8Array(await r.arrayBuffer());
  const put = `/api/v1/field/visits/${visit}/photos/${capture}`;
  return (await fl("PUT", put, { token: monteur, body: bytes, type: "image/jpeg" })).digest;
};
// The new meter: an eHZ-B of the register's Bauarten, its number new on every run.
const serial = String(Date.now()).slice(-8);
const din = `1XMB0A${serial}`;
await fl("POST", `/api/v1/field/visits/${visit}/submit`, {
  token: monteur,
  body: {
    captures: {
      "old-serial": { kind: "scan", value: done.serial, entered: "scanned" },
      "old-reading": { kind: "reading", values: { "1.8.0": "48211.4" } },
      "old-photo": { kind: "photo", digest: await photo("old-photo", "alt-zaehler.jpg"), kept: null },
      marks: { kind: "choice", option: "intact" },
      "new-serial": { kind: "scan", value: din, entered: "scanned" },
      "new-reading": { kind: "reading", values: { "1.8.0": "0" } },
      "new-photo": { kind: "photo", digest: await photo("new-photo", "neu-zaehler.jpg"), kept: null },
      "new-number": { kind: "text", value: din },
      "new-approval": { kind: "text", value: "DE-10-MI003-MST002" },
      "new-marking-year": { kind: "text", value: today.slice(0, 4) },
    },
  },
});
await fl("POST", `/api/v1/jobs/${done.id}/acceptance`, {
  token: coordinator,
  body: { decision: "accept", defects: [], note: null },
});
say(`    ${done.reference}: Jonas Keller tauscht ${done.serial} gegen ${din}; abgenommen.`);
await fl("POST", `/api/v1/jobs/${cancelled.id}/cancel`, {
  token: coordinator,
  body: { reason: "Gebäude wird abgerissen." },
});
say(`    ${cancelled.reference}: storniert (Gebäude wird abgerissen).`);

// 4 · The outcomes, judged.
const terminal = new Set(["completed", "failed", "cancelled"]);
const final = await until("Ergebnisse zurück", async () => {
  const all = await Promise.all(
    sent.map((r) => np("GET", `/api/v1/work/${encodeURIComponent(r.reference)}`)),
  );
  return all.every((r) => r.lines.every((l) => terminal.has(l.state))) ? all : null;
});
// fieldlink makes one job per line, its reference `<client_reference>#<line>`.
const lines = final.flatMap((r) => r.lines.map((l) => `${r.reference}#${l.line}`));
const orders = [];
for (const ref of lines) {
  orders.push(...(await fl("GET", `/api/v1/jobs?reference=${encodeURIComponent(ref)}`, { token: coordinator })).items);
}
const meter = await np("GET", `/api/v1/devices/${din}`).catch(() => null);
const checks = [
  [`jeder Auftrag kam einmal an (${orders.length} Jobs für ${lines.length} Zeilen)`, orders.length === lines.length && same],
  [
    `jede Zeile ist abgeschlossen (${final.flatMap((r) => r.lines.map((l) => l.state)).join(", ")})`,
    final.every((r) => r.lines.every((l) => terminal.has(l.state))),
  ],
  [`${din} steht im Register, Frist ${meter?.frist?.summary ?? "–"}`, Boolean(meter?.installed && meter?.frist?.due)],
];
say("4 · Urteil:");
for (const [line, ok] of checks) say(`    ${ok ? "✓" : "✗"} ${line}`);
process.exit(checks.every(([, ok]) => ok) ? 0 : 1);
