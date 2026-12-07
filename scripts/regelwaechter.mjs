#!/usr/bin/env node
// Der Regelwächter: does every sentence nameplate quotes as law still stand where it says?
//
//   nameplate quellen --json | node scripts/regelwaechter.mjs
//
// An HTML source (gesetze-im-internet.de) must contain each of its quotes verbatim, with
// whitespace, soft hyphens and non-breaking spaces normalised. A PDF source is compared by
// its SHA-256: a new file means a person reads the quotes again. Prints what moved, as
// Markdown for an issue. Exit 0 all quotes stand, 1 something moved, 2 a source was not
// reachable (the run says nothing about the law then).

import { createHash } from "node:crypto";

const input = await new Promise((done) => {
  let s = "";
  process.stdin.setEncoding("utf8");
  process.stdin.on("data", (c) => {
    s += c;
  });
  process.stdin.on("end", () => done(s));
});
const { quellen } = JSON.parse(input);

const ENTITIES = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'", nbsp: " ", shy: "" };

/** The page as text: no tags, entities decoded, one space for any run of white. */
function text(html) {
  return normal(
    html
      .replace(/<(script|style)[\s\S]*?<\/\1>/gi, " ")
      // A list's numbers are layout: „werden, 1. nachdem“ is quoted „werden, nachdem“.
      .replace(/<dt[^>]*>[\s\S]*?<\/dt>/gi, " ")
      // Inline markup joins: „m<sup>3</sup>/h“ is „m3/h“.
      .replace(/<\/?(sup|sub|span|a|b|i|em|strong|abbr)\b[^>]*>/gi, "")
      .replace(/<[^>]+>/g, " ")
      .replace(/&#x([0-9a-f]+);/gi, (_, h) => String.fromCodePoint(Number.parseInt(h, 16)))
      .replace(/&#(\d+);/g, (_, d) => String.fromCodePoint(Number(d)))
      .replace(/&([a-z]+);/gi, (m, n) => ENTITIES[n.toLowerCase()] ?? m),
  );
}

function normal(s) {
  return s
    .replace(/\u00ad/g, "")
    .replace(/[\u00a0\u2007\u202f\s]+/g, " ")
    .trim();
}

/**
 * The quote is on the page as it is, or as a sentence's lead-in and one of its numbered
 * items (MessEG § 37 Abs. 1: „… verwendet werden, | wenn die Eichfrist …“).
 */
function stands(page, quote) {
  if (page.includes(quote)) return true;
  for (let i = quote.indexOf(", "); i > 0; i = quote.indexOf(", ", i + 1)) {
    if (page.includes(quote.slice(0, i + 1)) && page.includes(quote.slice(i + 2))) return true;
  }
  return false;
}

async function fetchSource(url) {
  const r = await fetch(url, {
    headers: { "user-agent": "nameplate-regelwaechter (+https://github.com/hupe1980/nameplate)" },
    signal: AbortSignal.timeout(30_000),
  });
  if (!r.ok) throw new Error(`HTTP ${r.status}`);
  const bytes = new Uint8Array(await r.arrayBuffer());
  const charset = /charset=([\w-]+)/i.exec(r.headers.get("content-type") ?? "")?.[1] ?? "utf-8";
  return { bytes, charset };
}

const moved = [];
const unreachable = [];
let checked = 0;
for (const q of quellen) {
  let got;
  try {
    got = await fetchSource(q.url);
  } catch (e) {
    unreachable.push(`- **${q.title}**: nicht abrufbar (${e.message}) – ${q.url}`);
    continue;
  }
  if (q.sha256) {
    const digest = createHash("sha256").update(got.bytes).digest("hex");
    checked += q.citations.length;
    if (digest !== q.sha256) {
      moved.push(
        `- **${q.title}**: die Datei ist eine andere (SHA-256 ${digest.slice(0, 12)}…, erwartet ${q.sha256.slice(0, 12)}…). Lies diese ${q.citations.length} Zitate nach:`,
        ...q.citations.map((c) => `  - ${c.rule}`),
      );
    }
    continue;
  }
  const page = text(new TextDecoder(got.charset).decode(got.bytes));
  for (const c of q.citations) {
    checked += 1;
    if (!stands(page, normal(c.quote))) {
      moved.push(`- **${c.rule}** (${q.url}): „${c.quote.slice(0, 120)}${c.quote.length > 120 ? "…" : ""}“ steht dort nicht mehr so.`);
    }
  }
}

const lines = [];
if (moved.length) lines.push("## Zitate, die sich bewegt haben", "", ...moved, "");
if (unreachable.length) lines.push("## Nicht erreichbar", "", ...unreachable, "");
if (!moved.length && !unreachable.length) lines.push(`Alle ${checked} Zitate stehen, wo nameplate sie zitiert.`);
else
  lines.push(
    "Ein Zitat, das sich bewegt hat, heißt: der Wortlaut in `crates/nameplate-core/src/citations.rs` und womöglich die Regel selbst müssen nachgezogen werden. Die Eichfristen, die nameplate herleitet, gelten bis dahin nach dem alten Wortlaut.",
  );
console.log(lines.join("\n"));
process.exit(moved.length ? 1 : unreachable.length ? 2 : 0);
