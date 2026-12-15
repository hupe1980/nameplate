// The built site keeps its content security policy (001-eichfrist-regel/SR-001), and the AI
// page shows what the eval reports hold.
//
// usage: node scripts/site-check.mjs [site/public]
//
// Every page carries the policy and no inline script, style or event handler, so the
// policy holds as written; no script writes markup (innerHTML and friends), so text from
// an answer can never become an element; the calculator's module is where the page looks.
import { readFileSync, readdirSync, existsSync } from "node:fs";
import { join, relative } from "node:path";

const root = process.argv[2] ?? "site/public";
const files = (dir) => readdirSync(dir, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? files(join(dir, e.name)) : [join(dir, e.name)]));
const all = files(root);
const problems = [];
const fail = (file, what) => problems.push(`${relative(root, file)}: ${what}`);

const POLICY = /<meta\b[^>]*http-equiv="?Content-Security-Policy"?[^>]*>/i;
for (const file of all.filter((f) => f.endsWith(".html"))) {
  const html = readFileSync(file, "utf8");
  const policy = html.match(POLICY)?.[0].match(/content="([^"]+)"/)?.[1];
  if (!policy) fail(file, "no Content-Security-Policy");
  else {
    if (!/script-src 'self'/.test(policy)) fail(file, "script-src is not 'self'");
    if (/unsafe-inline|unsafe-eval'/.test(policy.replace("'wasm-unsafe-eval'", ""))) fail(file, "the policy allows inline code or eval");
    if (!/object-src 'none'/.test(policy) || !/base-uri 'none'/.test(policy)) fail(file, "object-src or base-uri not 'none'");
  }
  for (const m of html.matchAll(/<script\b([^>]*)>/gi)) {
    if (!/\bsrc=/.test(m[1]) && !/application\/ld\+json/.test(m[1])) fail(file, "inline <script>");
  }
  if (/<style\b/i.test(html)) fail(file, "inline <style>");
  if (/\sstyle=/i.test(html)) fail(file, "style attribute");
  if (/\son[a-z]+=/i.test(html)) fail(file, "event handler attribute");
}

const SINKS = /\b(innerHTML|outerHTML|insertAdjacentHTML|document\.write|eval\s*\(|new Function)\b/;
for (const file of all.filter((f) => f.endsWith(".js"))) {
  const js = readFileSync(file, "utf8");
  const m = js.match(SINKS);
  if (m) fail(file, `writes markup or evaluates code (${m[1]})`);
}

const calculator = join(root, "calculator", "index.html");
if (!existsSync(calculator)) fail(calculator, "missing");
else {
  const wasm = readFileSync(calculator, "utf8").match(/data-wasm="?([^" >]+)/)?.[1];
  const local = wasm && join(root, new URL(wasm).pathname.replace(/^\/nameplate\//, "").replace(/^\//, ""));
  if (!local || !existsSync(local)) fail(calculator, `the module ${wasm} is not in the build (run just wasm)`);
}

// The AI page's numbers are the committed reports' (010-nachweis/FR-006): one row per
// report in each language, each set's figure as the report has it.
const SETS = ["questions", "bauarten", "dialects", "nameplates"];
const reports = readdirSync("evals/results").filter((f) => f.endsWith(".json"));
for (const [page, comma] of [["site/content/docs/ai.md", false], ["site/content/docs/ai.de.md", true]]) {
  const rows = readFileSync(page, "utf8").split("\n").filter((l) => l.startsWith("| `"));
  for (const name of reports) {
    const report = JSON.parse(readFileSync(join("evals/results", name), "utf8"));
    const row = rows.find((l) => l.startsWith(`| \`${report.model}\``));
    if (!row) {
      problems.push(`${page}: no row for ${name} (${report.model})`);
      continue;
    }
    const cells = row.split("|").slice(1, -1).map((c) => c.trim()).slice(-SETS.length);
    SETS.forEach((set, i) => {
      const r = report.sets.find((x) => x.set === set);
      const figure = r ? `${r.percent.toFixed(1)} %`.replace(".", comma ? "," : ".") : "–";
      if (!cells[i]?.startsWith(figure)) problems.push(`${page}: ${report.model} ${set} shows "${cells[i]}", the report ${figure}`);
    });
  }
}

if (problems.length) {
  console.error(problems.join("\n"));
  process.exit(1);
}
console.log(`${all.filter((f) => f.endsWith(".html")).length} pages: policy holds, no inline code, no markup sinks; ${reports.length} eval reports on the AI page`);
