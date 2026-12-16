import test from "node:test";
import assert from "node:assert/strict";
import { computeFrenchVatFromSiren, isValidLuhn, validateVatSyntax, verifyEuCompanyBundle } from "./src/index.mjs";
import { MCP_TOOLS, handleMcpRequest } from "./src/mcp.mjs";

test("French SIREN Luhn + official mod-97 VAT key + EU 27+XI syntax validation", () => {
  assert.equal(isValidLuhn("424761419"), true);
  assert.equal(isValidLuhn("424761418"), false);
  assert.equal(computeFrenchVatFromSiren("424761419"), "FR22424761419");
  assert.equal(computeFrenchVatFromSiren("775670417"), "FR81775670417");
  assert.equal(validateVatSyntax("FR81775670417").valid, true);
  assert.equal(validateVatSyntax("FR00775670417").valid, false);
  assert.equal(validateVatSyntax("BE0202239951").valid, true);
  assert.equal(validateVatSyntax("DE129274202").valid, true);
});

test("Unified company bundle scores BLOCK on BODACC insolvency and emits deterministic SHA-256", async () => {
  const mockFetch = async (url) => {
    const s = String(url);
    if (s.includes("vies")) return { ok: true, json: async () => ({ valid: true, name: "ACME SAS", requestDate: "2026-12-16" }) };
    if (s.includes("recherche-entreprises")) return { ok: true, json: async () => ({ results: [{ siren: "424761419", nom_complet: "OVH SAS", etat_administratif: "A", activite_principale: "63.11Z" }] }) };
    if (s.includes("bodacc")) return { ok: true, json: async () => ({ results: [{ dateparution: "2026-11-01", typeavis_lib: "Liquidation judiciaire", tribunal: "TC Lille" }] }) };
    if (s.includes("peppol")) return { ok: true, json: async () => ({ matches: [] }) };
    return { ok: false, json: async () => ({}) };
  };
  const out = await verifyEuCompanyBundle({ vatNumber: "FR22424761419", siren: "424761419" }, mockFetch);
  assert.equal(out.decision, "BLOCK");
  assert.equal(out.france.bodacc.insolvencyAlert, true);
  assert.match(out.sha256Digest, /^[a-f0-9]{64}$/);
});

test("MCP stdio server handles initialize, tools/list, and tools/call cleanly", async () => {
  const init = await handleMcpRequest({ jsonrpc: "2.0", id: 1, method: "initialize" });
  assert.equal(init.result.serverInfo.name, "eu-vat-siret-peppol-mcp");

  const list = await handleMcpRequest({ jsonrpc: "2.0", id: 2, method: "tools/list" });
  assert.equal(list.result.tools.length, MCP_TOOLS.length);

  const mockFetch = async () => ({ ok: true, json: async () => ({ valid: true, name: "PROXIMUS SA" }) });
  const call = await handleMcpRequest({ jsonrpc: "2.0", id: 3, method: "tools/call", params: { name: "verify_eu_vat", arguments: { vatNumber: "BE0202239951" } } }, mockFetch);
  const parsed = JSON.parse(call.result.content[0].text);
  assert.equal(parsed.liveValid, true);
  assert.equal(parsed.normalized, "BE0202239951");
});
