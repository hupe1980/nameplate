#!/usr/bin/env node
// imsys's gateway states, signed and delivered to a running `just serve`: one gateway whose
// certificate ends soon and that hears a meter installed elsewhere, one silent for three
// weeks, and imsys's own example, a gateway the register does not know. Afterwards the desk's
// Gateways page and the Befunde show each case.
//
//   node scripts/gateway-example.mjs [api] [hooks]
//
// The key is NAMEPLATE_GATEWAY_HOOK_SECRET, as `serve` has it. Development only.

import { createHmac, randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";

const api = process.argv[2] ?? "http://127.0.0.1:8080";
const hooks = process.argv[3] ?? "http://127.0.0.1:8280";
const secret = process.env.NAMEPLATE_GATEWAY_HOOK_SECRET;
if (!secret?.startsWith("whsec_")) {
  console.error("NAMEPLATE_GATEWAY_HOOK_SECRET fehlt: derselbe Schlüssel wie beim laufenden serve.");
  process.exit(2);
}
const example = JSON.parse(
  readFileSync(
    new URL(
      "../services/nameplated/tests/contracts/imsys/de.imsys.gateway.state.changed.example.json",
      import.meta.url,
    ),
  ),
);

async function get(path) {
  const r = await fetch(api + path);
  if (!r.ok) throw new Error(`${path}: ${r.status} ${await r.text()}`);
  return r.json();
}

/** Standard Webhooks: v1, HMAC-SHA256 over `id.timestamp.body` with the decoded key. */
async function deliver(event) {
  const body = JSON.stringify(event);
  const id = `msg_${randomUUID()}`;
  const ts = Math.floor(Date.now() / 1000).toString();
  const key = Buffer.from(secret.slice("whsec_".length), "base64");
  const sig = createHmac("sha256", key).update(`${id}.${ts}.${body}`).digest("base64");
  const r = await fetch(`${hooks}/hooks/gateway-state`, {
    method: "POST",
    headers: {
      "content-type": "application/cloudevents+json",
      "webhook-id": id,
      "webhook-timestamp": ts,
      "webhook-signature": `v1,${sig}`,
    },
    body,
  });
  if (r.status !== 204) throw new Error(`${event.data.identification}: ${r.status} ${await r.text()}`);
}

const at = (day, days, time = "06:50:00") => {
  const d = new Date(`${day}T${time}Z`);
  d.setUTCDate(d.getUTCDate() + days);
  return d.toISOString().replace(/\.\d{3}Z$/, "Z");
};

function event(data, n) {
  return {
    ...example,
    id: randomUUID(),
    time: new Date().toISOString().replace(/\.\d{3}Z$/, "Z"),
    partitionkey: `gateway:${data.gateway}`,
    data: { ...example.data, revision: n, ...data },
  };
}

const today = (await get("/api/v1/horizon")).as_of.today;
const gateways = (await get(`/api/v1/devices?q=${encodeURIComponent("zeile:6.8 ist:eingebaut")}&limit=2`)).items;
const meters = (
  await get(`/api/v1/devices?q=${encodeURIComponent("sparte:strom ist:eingebaut -zeile:6.8")}&limit=40`)
).items;
if (gateways.length < 2) throw new Error("Zu wenige eingebaute Gateways: erst just seed.");
const [g1, g2] = await Promise.all(gateways.map((g) => get(`/api/v1/devices/${g.device}`)));
const far = meters.findLast((m) => m.place && m.place !== g1.installed?.place);
const meter = far && (await get(`/api/v1/devices/${far.device}`));

const sent = [];
await deliver(
  event(
    {
      gateway: "0e545354000000a001",
      identification: g1.din,
      certificate_expires: at(today, 45, "08:14:00"),
      last_contact: at(today, 0),
      state: {
        ...example.data.state,
        read_at: at(today, 0),
        meters: meter
          ? [{ identification: `${meter.bauart.flag}${meter.serial}`, last_seen: at(today, 0, "06:49:40") }]
          : [],
      },
    },
    7,
  ),
);
sent.push(`${g1.din}: Zertifikat endet in 45 Tagen${meter ? `, hört ${meter.number} aus ${far.place}` : ""}`);
await deliver(
  event(
    {
      gateway: "0e545354000000a002",
      identification: g2.din,
      last_contact: at(today, -21),
      state: { ...example.data.state, read_at: at(today, -21), meters: [] },
    },
    4,
  ),
);
sent.push(`${g2.din}: seit 21 Tagen stumm`);
await deliver(event({}, example.data.revision));
sent.push(`${example.data.identification}: imsys’ Beispiel, im Register unbekannt`);
console.log(`Zugestellt an ${hooks}/hooks/gateway-state:`);
for (const s of sent) console.log(`  ✓ ${s}`);
console.log(`Ansehen: ${api}/gateways`);
