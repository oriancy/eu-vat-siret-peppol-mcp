import readline from "node:readline";
import {
  checkFranceSirenAndBodacc,
  checkPeppolReachability,
  checkViesVat,
  verifyEuCompanyBundle,
} from "./index.mjs";

export const MCP_TOOLS = [
  {
    name: "verify_eu_vat",
    description: "Validate EU VAT syntax (27 EU+XI + French mod-97 key) and check live validity against the official European Commission VIES API.",
    inputSchema: {
      type: "object",
      properties: { vatNumber: { type: "string", description: "EU VAT number, e.g. FR81775670417 or BE0202239951" } },
      required: ["vatNumber"],
    },
  },
  {
    name: "verify_france_siren_bodacc",
    description: "Verify a French company SIREN/SIRET against official INSEE/DINUM records and screen DILA BODACC for judicial insolvency alerts.",
    inputSchema: {
      type: "object",
      properties: { siren: { type: "string", description: "9-digit SIREN or 14-digit SIRET" } },
      required: ["siren"],
    },
  },
  {
    name: "check_peppol_reachability",
    description: "Check whether a European B2B company or VAT/SIREN identifier is registered in the official OpenPeppol SMP Directory (Belgium 2026 / EU e-invoicing).",
    inputSchema: {
      type: "object",
      properties: { query: { type: "string", description: "VAT number, SIREN, BCE number, or company name" } },
      required: ["query"],
    },
  },
  {
    name: "verify_eu_company_bundle",
    description: "Run unified EU VAT (VIES) + France INSEE/BODACC + OpenPeppol check with PASS/REVIEW/BLOCK decision and SHA-256 audit digest.",
    inputSchema: {
      type: "object",
      properties: {
        vatNumber: { type: "string" },
        siren: { type: "string" },
        peppolQuery: { type: "string" },
      },
    },
  },
];

export async function handleMcpRequest(req, fetchImpl = fetch) {
  const id = req?.id ?? null;
  if (req?.method === "initialize") {
    return {
      jsonrpc: "2.0",
      id,
      result: {
        protocolVersion: "2024-11-05",
        capabilities: { tools: {} },
        serverInfo: { name: "eu-vat-siret-peppol-mcp", version: "1.0.0" },
        instructions: "Read-only EU B2B compliance verifier (VIES EU VAT, France INSEE SIREN/SIRET + DILA BODACC insolvency, OpenPeppol SMP Directory). Use verify_eu_company_bundle for a full multi-registry check with SHA-256 audit digest, or an individual tool for a single lookup. All tools are read-only and idempotent with zero write side effects.",
      },
    };
  }
  if (req?.method === "notifications/initialized") return null;
  if (req?.method === "tools/list") {
    return { jsonrpc: "2.0", id, result: { tools: MCP_TOOLS.map((t) => ({ annotations: { readOnlyHint: true, destructiveHint: false, idempotentHint: true, openWorldHint: true }, ...t })) } };
  }
  if (req?.method === "tools/call") {
    const name = req?.params?.name;
    const args = req?.params?.arguments || {};
    let data;
    if (name === "verify_eu_vat") data = await checkViesVat(args.vatNumber, fetchImpl);
    else if (name === "verify_france_siren_bodacc") data = await checkFranceSirenAndBodacc(args.siren, fetchImpl);
    else if (name === "check_peppol_reachability") data = await checkPeppolReachability(args.query, fetchImpl);
    else if (name === "verify_eu_company_bundle") data = await verifyEuCompanyBundle(args, fetchImpl);
    else return { jsonrpc: "2.0", id, error: { code: -32601, message: `Unknown tool: ${name}` } };

    return {
      jsonrpc: "2.0",
      id,
      result: { content: [{ type: "text", text: JSON.stringify(data, null, 2) }] },
    };
  }
  return { jsonrpc: "2.0", id, error: { code: -32601, message: `Method not found: ${req?.method}` } };
}

export function startMcpStdioServer() {
  const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
  rl.on("line", async (line) => {
    const trimmed = line.trim();
    if (!trimmed) return;
    try {
      const req = JSON.parse(trimmed);
      const res = await handleMcpRequest(req);
      if (res) process.stdout.write(`${JSON.stringify(res)}\n`);
    } catch (err) {
      process.stdout.write(`${JSON.stringify({ jsonrpc: "2.0", id: null, error: { code: -32700, message: err?.message || "Parse error" } })}\n`);
    }
  });
}
