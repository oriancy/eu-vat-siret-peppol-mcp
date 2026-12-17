# EU VAT (VIES), France SIREN/BODACC & OpenPeppol CLI + MCP Server

[![Glama MCP Server](https://glama.ai/mcp/servers/@oriancy/eu-vat-siret-peppol-mcp/badge)](https://glama.ai/mcp/servers/@oriancy/eu-vat-siret-peppol-mcp)

Zero-dependency open-source (**MIT**) Node.js **CLI** and **Model Context Protocol (MCP) server** verifying European B2B companies directly against official sovereign registries — **zero API keys required, zero personal PII collected**.

Built for **Belgium 2026 Mandatory Peppol**, **France 2026–2027 Facturation Électronique (SIREN/SIRET + BODACC)**, **Germany E-Rechnung**, **Spain VeriFactu**, KYB automation, and AI agents (`Claude Desktop`, `Cursor`, `Windsurf`, `Codex`, `n8n`, `HubSpot Breeze`).

> **Live Browser Checker (8 Registries, Zero Login):** [https://certivat.oriancy.com/check](https://certivat.oriancy.com/check)
> **Native HubSpot CRM App (0 HubSpot Credits):** [https://certivat.oriancy.com/](https://certivat.oriancy.com/)

---

## Official Registries Supported (€0 API Cost)

| Registry | Scope | What It Verifies |
| :--- | :--- | :--- |
| **EC VIES** | 27 EU Member States + `XI` | Live intra-EU VAT validity + offline regex & French mod-97 key check |
| **INSEE / DINUM** | France (`SIREN` / `SIRET`) | Active/closed administrative status, legal name, NAF activity code, HQ SIRET |
| **DILA BODACC** | France | Judicial insolvency (*redressement* / *liquidation judiciaire*) screening |
| **OpenPeppol SMP** | Belgium 2026 + EU | Live Peppol e-invoicing network reachability & supported document types |

## Quick Start (CLI)

```bash
git clone https://github.com/oriancy/eu-vat-siret-peppol-mcp.git
cd eu-vat-siret-peppol-mcp
npm test

# 1. Offline EU VAT syntax + French mod-97 checksum
node bin/cli.mjs syntax FR81775670417

# 2. Live EC VIES VAT check
node bin/cli.mjs vat BE0202239951

# 3. Live France INSEE SIREN + DILA BODACC insolvency screen
node bin/cli.mjs siren 424761419

# 4. Live OpenPeppol SMP reachability check
node bin/cli.mjs peppol BE0202239951

# 5. Unified PASS/REVIEW/BLOCK compliance bundle + SHA-256 digest
node bin/cli.mjs company --vat FR22424761419 --siren 424761419
```

## Model Context Protocol (MCP) Setup (Claude Desktop / Cursor)

```json
{
  "mcpServers": {
    "eu-vat-peppol": {
      "command": "node",
      "args": ["/path/to/eu-vat-siret-peppol-mcp/bin/cli.mjs", "--mcp"]
    }
  }
}
```

### Exposed MCP Tools
- `verify_eu_vat` — Syntax + mod-97 + live EC VIES lookup
- `verify_france_siren_bodacc` — INSEE SIREN/SIRET status + DILA BODACC insolvency alerts
- `check_peppol_reachability` — Live OpenPeppol SMP directory lookup
- `verify_eu_company_bundle` — Combined PASS/REVIEW/BLOCK compliance dossier + SHA-256 audit hash

---

## Need Native HubSpot CRM Automation or Bulk Agency CSV Audits?

- **Native HubSpot CRM App (`0` HubSpot Credits, React CRM Card + Workflow Action + 8 Registries incl. UK Companies House, Norway Brreg, Finland PRH & GLEIF LEI):** [Install Free on HubSpot](https://certivat.oriancy.com/oauth/install?beta=FOUNDING-PARTNER-2026&src=github_mcp)
- **Standalone White-Label Bulk CRM CSV Cleaner Kit (€79 one-time, instant download, zero HubSpot OAuth):** [Get the Offline Batch Cleaner Kit on Polar](https://buy.polar.sh/polar_cl_j8t21j3ohNRkLYZYgpG4OJIbCuof4bE5yrwWG2ZAJgJ) — cleans thousands of HubSpot/CRM companies locally and exports 4 anti-breakage import CSVs + a white-label SHA-256 HTML client audit report.

## License

MIT © [Oriancy](https://certivat.oriancy.com/)