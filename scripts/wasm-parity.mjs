// The browser module and the command line answer with the same bytes.
//
// usage: node scripts/wasm-parity.mjs <nameplate_wasm.wasm> <nameplate binary>
//
// Instantiates the module with no imports (it must need none), sends every golden request
// plus a few refusals through np_call and through `nameplate rule`, and compares bytes.
// Also enforces the size budget: 640 KiB raw, 160 KiB brotli.
import { readFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { brotliCompressSync, constants } from "node:zlib";

const [wasmPath, binPath] = process.argv.slice(2);
if (!wasmPath || !binPath) {
  console.error("usage: node scripts/wasm-parity.mjs <nameplate_wasm.wasm> <nameplate binary>");
  process.exit(2);
}

const bytes = readFileSync(wasmPath);
const brotli = brotliCompressSync(bytes, { params: { [constants.BROTLI_PARAM_QUALITY]: 11 } }).length;
const kib = (n) => `${(n / 1024).toFixed(0)} KiB`;
let failed = 0;
if (bytes.length > 640 * 1024 || brotli > 160 * 1024) {
  console.error(`size budget exceeded: ${kib(bytes.length)} raw, ${kib(brotli)} brotli`);
  failed++;
}

const mod = new WebAssembly.Module(bytes);
const imports = WebAssembly.Module.imports(mod);
if (imports.length > 0) {
  console.error(`the module imports ${imports.map((i) => `${i.module}.${i.name}`).join(", ")}`);
  process.exit(1);
}
const { np_alloc, np_free, np_call, memory } = new WebAssembly.Instance(mod, {}).exports;

function wasm(request) {
  const input = new TextEncoder().encode(request);
  const ptr = np_alloc(input.length);
  new Uint8Array(memory.buffer, ptr, input.length).set(input);
  const packed = np_call(ptr, input.length);
  np_free(ptr, input.length);
  const outPtr = Number(packed >> 32n);
  const outLen = Number(packed & 0xffffffffn);
  const answer = new TextDecoder().decode(new Uint8Array(memory.buffer, outPtr, outLen).slice());
  np_free(outPtr, outLen);
  return answer;
}

function native(request) {
  try {
    return execFileSync(binPath, ["rule"], { input: request }).toString();
  } catch (e) {
    // A refusal exits 1 and still answers on stdout.
    if (e.status === 1) return e.stdout.toString();
    throw e;
  }
}

const cases = JSON.parse(readFileSync(new URL("../crates/nameplate-core/tests/golden/cases.json", import.meta.url)));
const requests = cases.map((c) => [c.id, JSON.stringify(c.request)]);
requests.push(["malformed", "{"], ["unknown-op", '{"op":"x"}'], ["control", '{"op":"losnummer","value":"\u001b[31m"}']);

for (const [id, request] of requests) {
  const a = wasm(request);
  const b = native(request);
  if (a !== b) {
    console.error(`${id}: wasm and native differ\n  wasm:   ${a.slice(0, 200)}\n  native: ${b.slice(0, 200)}`);
    failed++;
  }
}
console.log(`${requests.length} requests, ${kib(bytes.length)} raw, ${kib(brotli)} brotli, ${failed ? `${failed} failed` : "identical"}`);
process.exit(failed ? 1 : 0);
