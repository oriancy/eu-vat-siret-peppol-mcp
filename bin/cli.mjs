#!/usr/bin/env node
import {
  checkFranceSirenAndBodacc,
  checkPeppolReachability,
  checkViesVat,
  validateVatSyntax,
  verifyEuCompanyBundle,
} from "../src/index.mjs";
import { startMcpStdioServer } from "../src/mcp.mjs";

const argv = process.argv.slice(2);
if (argv.includes("--mcp") || argv[0] === "mcp") {
  startMcpStdioServer();
} else {
  const cmd = argv[0] || "help";
  if (cmd === "syntax" && argv[1]) {
    console.log(JSON.stringify(validateVatSyntax(argv[1]), null, 2));
  } else if (cmd === "vat" && argv[1]) {
    console.log(JSON.stringify(await checkViesVat(argv[1]), null, 2));
  } else if (cmd === "siren" && argv[1]) {
    console.log(JSON.stringify(await checkFranceSirenAndBodacc(argv[1]), null, 2));
  } else if (cmd === "peppol" && argv[1]) {
    console.log(JSON.stringify(await checkPeppolReachability(argv.slice(1).join(" ")), null, 2));
  } else if (cmd === "company") {
    const getFlag = (f) => {
      const idx = argv.indexOf(f);
      return idx > -1 ? argv[idx + 1] : undefined;
    };
    console.log(JSON.stringify(await verifyEuCompanyBundle({ vatNumber: getFlag("--vat"), siren: getFlag("--siren"), peppolQuery: getFlag("--peppol") }), null, 2));
  } else {
    console.log(`eu-vat-siret-peppol-mcp v1.0.0 (MIT)
Commands:
  node bin/cli.mjs syntax FR81775670417
  node bin/cli.mjs vat FR81775670417
  node bin/cli.mjs siren 424761419
  node bin/cli.mjs peppol BE0202239951
  node bin/cli.mjs company --vat FR22424761419 --siren 424761419
  node bin/cli.mjs --mcp   # Start JSON-RPC 2.0 MCP stdio server (Claude / Cursor / n8n)

Live Web Checker: https://certivat.oriancy.com/check`);
  }
}
