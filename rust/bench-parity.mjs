#!/usr/bin/env node
import assert from "node:assert/strict";
import crypto from "node:crypto";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { performance } from "node:perf_hooks";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(__dirname, "..");
const NODE_BIN = process.execPath;
const NODE_CLI = path.join(REPO_ROOT, "bin", "cli.mjs");
const RUST_BIN = path.join(__dirname, "target", "release", "eu-vat-siret-peppol-mcp");
const OUT_JSON = path.join(__dirname, "benchmark-before-after.json");

if (!fs.existsSync(RUST_BIN)) {
  throw new Error(`Rust release binary missing at ${RUST_BIN}. Run: cargo build --release`);
}

function runCmd(cmd, args, { input = undefined, env = process.env } = {}) {
  const start = performance.now();
  const res = spawnSync(cmd, args, {
    input,
    env,
    encoding: "utf8",
    maxBuffer: 4 * 1024 * 1024,
  });
  const elapsedMs = performance.now() - start;
  if (res.error) throw res.error;
  return {
    status: res.status,
    stdout: res.stdout || "",
    stderr: res.stderr || "",
    elapsedMs,
  };
}

function runNode(args, opts) {
  return runCmd(NODE_BIN, [NODE_CLI, ...args], opts);
}

function runRust(args, opts) {
  return runCmd(RUST_BIN, args, opts);
}

function measurePeakRssBytes(cmd, args, input) {
  const samples = [];
  for (let i = 0; i < 3; i += 1) {
    const res = spawnSync("/usr/bin/time", ["-l", cmd, ...args], {
      input,
      encoding: "utf8",
      maxBuffer: 4 * 1024 * 1024,
    });
    if (res.error) throw res.error;
    const match = String(res.stderr || "").match(/^\s*(\d+)\s+maximum resident set size/m);
    if (!match) {
      throw new Error(`Unable to parse /usr/bin/time -l RSS from stderr:\n${res.stderr}`);
    }
    samples.push(Number(match[1]));
  }
  samples.sort((a, b) => a - b);
  return samples[Math.floor(samples.length / 2)];
}

function median(values) {
  const sorted = [...values].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  return sorted.length % 2 === 0 ? (sorted[mid - 1] + sorted[mid]) / 2 : sorted[mid];
}

function round2(n) {
  return Math.round(n * 100) / 100;
}

function bench(cmd, args, { runs = 10, input = undefined } = {}) {
  // 1 warmup run for both targets
  runCmd(cmd, args, { input });
  const times = [];
  for (let i = 0; i < runs; i += 1) {
    const r = runCmd(cmd, args, { input });
    assert.equal(r.status, 0, `Benchmark command failed (${cmd} ${args.join(" ")}): ${r.stderr}`);
    times.push(r.elapsedMs);
  }
  const peakRssBytes = measurePeakRssBytes(cmd, args, input);
  const sum = times.reduce((a, b) => a + b, 0);
  return {
    runs,
    p50Ms: round2(median(times)),
    minMs: round2(Math.min(...times)),
    maxMs: round2(Math.max(...times)),
    meanMs: round2(sum / times.length),
    peakRssBytes,
    peakRssMb: round2(peakRssBytes / (1024 * 1024)),
  };
}

// ============================================================================
// 1. Differential Parity 1:1 (Node vs Rust) on ALL offline CLI + MCP commands
// ============================================================================
const parityResults = [];
function check(name, fn) {
  fn();
  parityResults.push({ name, status: "PASS" });
}

check("CLI --help exact stdout & exit code", () => {
  const n = runNode(["--help"]);
  const r = runRust(["--help"]);
  assert.equal(n.status, 0);
  assert.equal(r.status, 0);
  assert.equal(r.stdout, n.stdout);
});

check("CLI no-args help exact stdout", () => {
  const n = runNode([]);
  const r = runRust([]);
  assert.equal(r.status, n.status);
  assert.equal(r.stdout, n.stdout);
});

const syntaxCases = [
  ["valid FR", "FR81775670417"],
  ["valid FR lowercase+spaces", "fr 81-775 670 417"],
  ["valid FR OVH", "FR22424761419"],
  ["valid FR alpha key", "FRXX424761419"],
  ["valid BE", "BE0202239951"],
  ["valid DE", "DE129274202"],
  ["valid AT", "ATU12345678"],
  ["valid IE legacy +", "IE1+23456A"],
  ["valid NL", "NL123456789B01"],
  ["valid XI GD", "XIGD123"],
  ["invalid format DE", "DE123"],
  ["invalid format BE leading 9", "BE9999999999"],
  ["bad FR mod-97 key", "FR00775670417"],
  ["unsupported country US", "US123456789"],
  ["single char prefix", "X"],
];

for (const [label, vat] of syntaxCases) {
  check(`CLI syntax (${label}: ${vat}) exact JSON parity`, () => {
    const n = runNode(["syntax", vat]);
    const r = runRust(["syntax", vat]);
    assert.equal(r.status, n.status);
    assert.deepStrictEqual(JSON.parse(r.stdout), JSON.parse(n.stdout));
    assert.deepStrictEqual(Object.keys(JSON.parse(r.stdout)), Object.keys(JSON.parse(n.stdout)));
    assert.equal(r.stdout, n.stdout);
  });
}

check("CLI vat offline SYNTAX_GUARD (bad FR mod-97)", () => {
  const n = runNode(["vat", "FR00775670417"]);
  const r = runRust(["vat", "FR00775670417"]);
  assert.equal(r.status, n.status);
  assert.deepStrictEqual(JSON.parse(r.stdout), JSON.parse(n.stdout));
  assert.equal(r.stdout, n.stdout);
});

check("CLI vat offline SYNTAX_GUARD (unsupported country)", () => {
  const n = runNode(["vat", "US123456789"]);
  const r = runRust(["vat", "US123456789"]);
  assert.equal(r.status, n.status);
  assert.deepStrictEqual(JSON.parse(r.stdout), JSON.parse(n.stdout));
  assert.equal(r.stdout, n.stdout);
});

check("CLI siren offline INVALID_SIREN_LENGTH", () => {
  const n = runNode(["siren", "12345"]);
  const r = runRust(["siren", "12345"]);
  assert.equal(r.status, n.status);
  assert.deepStrictEqual(JSON.parse(r.stdout), JSON.parse(n.stdout));
  assert.equal(r.stdout, n.stdout);
});

check("CLI peppol offline QUERY_REQUIRED", () => {
  const n = runNode(["peppol", "   "]);
  const r = runRust(["peppol", "   "]);
  assert.equal(r.status, n.status);
  assert.deepStrictEqual(JSON.parse(r.stdout), JSON.parse(n.stdout));
  assert.equal(r.stdout, n.stdout);
});

check("CLI company offline empty bundle + deterministic SHA-256 verification", () => {
  const n = runNode(["company"]);
  const r = runRust(["company"]);
  assert.equal(r.status, 0);
  const nj = JSON.parse(n.stdout);
  const rj = JSON.parse(r.stdout);
  assert.deepStrictEqual(Object.keys(rj), Object.keys(nj));
  assert.equal(rj.decision, nj.decision);
  assert.equal(rj.vies, nj.vies);
  assert.equal(rj.france, nj.france);
  assert.equal(rj.peppol, nj.peppol);
  assert.match(rj.checkedAt, /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$/);
  const expectedDigest = crypto
    .createHash("sha256")
    .update(
      JSON.stringify({
        checkedAt: rj.checkedAt,
        decision: rj.decision,
        vies: rj.vies,
        france: rj.france,
        peppol: rj.peppol,
      })
    )
    .digest("hex");
  assert.equal(rj.sha256Digest, expectedDigest);
});

const MCP_VALID_LINES = [
  JSON.stringify({ jsonrpc: "2.0", id: 1, method: "initialize" }),
  JSON.stringify({ jsonrpc: "2.0", method: "notifications/initialized" }),
  JSON.stringify({ jsonrpc: "2.0", id: 2, method: "tools/list" }),
  JSON.stringify({
    jsonrpc: "2.0",
    id: 3,
    method: "tools/call",
    params: { name: "verify_eu_vat", arguments: { vatNumber: "FR00775670417" } },
  }),
  JSON.stringify({
    jsonrpc: "2.0",
    id: 4,
    method: "tools/call",
    params: { name: "verify_france_siren_bodacc", arguments: { siren: "123" } },
  }),
  JSON.stringify({
    jsonrpc: "2.0",
    id: 5,
    method: "tools/call",
    params: { name: "check_peppol_reachability", arguments: { query: "   " } },
  }),
  JSON.stringify({
    jsonrpc: "2.0",
    id: 6,
    method: "tools/call",
    params: { name: "verify_eu_company_bundle", arguments: {} },
  }),
  JSON.stringify({
    jsonrpc: "2.0",
    id: 7,
    method: "tools/call",
    params: { name: "unknown_tool", arguments: {} },
  }),
  JSON.stringify({ jsonrpc: "2.0", id: 8, method: "unknown/method" }),
];
const MCP_STDIN = `${MCP_VALID_LINES.join("\n")}\n`;

for (const flag of ["--mcp", "mcp"]) {
  check(`MCP stdio (${flag}) full JSON-RPC 2.0 session parity`, () => {
    const n = runNode([flag], { input: MCP_STDIN });
    const r = runRust([flag], { input: MCP_STDIN });
    assert.equal(n.status, 0);
    assert.equal(r.status, 0);

    const nLines = n.stdout.trim().split("\n").map((l) => JSON.parse(l));
    const rLines = r.stdout.trim().split("\n").map((l) => JSON.parse(l));
    // notifications/initialized yields no response -> 8 responses for 9 lines
    assert.equal(nLines.length, 8);
    assert.equal(rLines.length, 8);

    // Match by id (Node's async readline callback can reorder Promise.all vs synchronous returns)
    const byId = (arr) => new Map(arr.map((item) => [item.id, item]));
    const nMap = byId(nLines);
    const rMap = byId(rLines);

    for (const id of [1, 2, 3, 4, 5, 7, 8]) {
      assert.deepStrictEqual(rMap.get(id), nMap.get(id), `Mismatch on MCP response id=${id}`);
    }

    // id=6: verify_eu_company_bundle offline (checkedAt & sha256Digest vary by ms)
    const r6 = rMap.get(6);
    const n6 = nMap.get(6);
    assert.equal(r6.jsonrpc, "2.0");
    assert.equal(r6.id, 6);
    const rBundle = JSON.parse(r6.result.content[0].text);
    const nBundle = JSON.parse(n6.result.content[0].text);
    assert.deepStrictEqual(Object.keys(rBundle), Object.keys(nBundle));
    assert.equal(rBundle.decision, nBundle.decision);
    assert.match(rBundle.sha256Digest, /^[a-f0-9]{64}$/);
  });
}

check("MCP stdio malformed JSON parse error (-32700) parity", () => {
  const n = runNode(["--mcp"], { input: "{not-valid-json\n" });
  const r = runRust(["--mcp"], { input: "{not-valid-json\n" });
  assert.equal(n.status, 0);
  assert.equal(r.status, 0);
  const nj = JSON.parse(n.stdout.trim());
  const rj = JSON.parse(r.stdout.trim());
  assert.equal(rj.jsonrpc, "2.0");
  assert.equal(rj.id, null);
  assert.equal(rj.error.code, -32700);
  assert.equal(nj.error.code, -32700);
  assert.equal(typeof rj.error.message, "string");
  assert.ok(rj.error.message.length > 0);
});

// ============================================================================
// 2. Benchmarks Before (Node) -> After (Rust)
// ============================================================================
const cliNode = bench(NODE_BIN, [NODE_CLI, "syntax", "FR81775670417"], { runs: 10 });
const cliRust = bench(RUST_BIN, ["syntax", "FR81775670417"], { runs: 10 });

const mcpNode = bench(NODE_BIN, [NODE_CLI, "--mcp"], { runs: 10, input: MCP_STDIN });
const mcpRust = bench(RUST_BIN, ["--mcp"], { runs: 10, input: MCP_STDIN });

const rustBinaryBytes = fs.statSync(RUST_BIN).size;
const nodeRuntimeBytes = fs.statSync(NODE_BIN).size;
const nodeSourceBytes =
  fs.statSync(path.join(REPO_ROOT, "src", "index.mjs")).size +
  fs.statSync(path.join(REPO_ROOT, "src", "mcp.mjs")).size +
  fs.statSync(path.join(REPO_ROOT, "bin", "cli.mjs")).size +
  fs.statSync(path.join(REPO_ROOT, "package.json")).size;

const report = {
  repo: "eu-vat-siret-peppol-mcp",
  generatedAt: new Date().toISOString(),
  environment: {
    platform: process.platform,
    arch: process.arch,
    nodeVersion: process.version,
  },
  parity: {
    totalChecks: parityResults.length,
    passed: parityResults.length,
    failed: 0,
    checks: parityResults,
  },
  footprint: {
    nodeSourceBytes,
    nodeRuntimeBinaryBytes: nodeRuntimeBytes,
    nodeRuntimeBinaryMb: round2(nodeRuntimeBytes / (1024 * 1024)),
    rustBinaryBytes,
    rustBinaryKb: round2(rustBinaryBytes / 1024),
  },
  benchmarks: {
    cliSyntax: {
      command: "syntax FR81775670417",
      beforeNode: cliNode,
      afterRust: cliRust,
      speedupP50x: round2(cliNode.p50Ms / cliRust.p50Ms),
      rssReductionx: round2(cliNode.peakRssBytes / cliRust.peakRssBytes),
    },
    mcpStdioSession: {
      command: "--mcp (9 JSON-RPC lines)",
      beforeNode: mcpNode,
      afterRust: mcpRust,
      speedupP50x: round2(mcpNode.p50Ms / mcpRust.p50Ms),
      rssReductionx: round2(mcpNode.peakRssBytes / mcpRust.peakRssBytes),
    },
  },
};

fs.writeFileSync(OUT_JSON, `${JSON.stringify(report, null, 2)}\n`, "utf8");

console.log(`PARITY: ${report.parity.passed}/${report.parity.totalChecks} PASS`);
console.log(
  `CLI syntax p50: Node ${cliNode.p50Ms} ms (${cliNode.peakRssMb} MB RSS) -> Rust ${cliRust.p50Ms} ms (${cliRust.peakRssMb} MB RSS) | ${report.benchmarks.cliSyntax.speedupP50x}x faster, ${report.benchmarks.cliSyntax.rssReductionx}x less RSS`
);
console.log(
  `MCP stdio  p50: Node ${mcpNode.p50Ms} ms (${mcpNode.peakRssMb} MB RSS) -> Rust ${mcpRust.p50Ms} ms (${mcpRust.peakRssMb} MB RSS) | ${report.benchmarks.mcpStdioSession.speedupP50x}x faster, ${report.benchmarks.mcpStdioSession.rssReductionx}x less RSS`
);
console.log(
  `Binary size: Rust ${report.footprint.rustBinaryKb} KB (${rustBinaryBytes} B) vs Node runtime ${report.footprint.nodeRuntimeBinaryMb} MB + ${nodeSourceBytes} B JS`
);
console.log(`Wrote ${OUT_JSON}`);
