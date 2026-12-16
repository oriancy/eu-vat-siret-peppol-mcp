import crypto from "node:crypto";

export const EU_VAT_PATTERNS = Object.freeze({
  AT: /^ATU\d{8}$/,
  BE: /^BE[01]\d{9}$/,
  BG: /^BG\d{9,10}$/,
  CY: /^CY\d{8}[A-Z]$/,
  CZ: /^CZ\d{8,10}$/,
  DE: /^DE\d{9}$/,
  DK: /^DK\d{8}$/,
  EE: /^EE\d{9}$/,
  EL: /^EL\d{9}$/,
  ES: /^ES[A-Z0-9]\d{7}[A-Z0-9]$/,
  FI: /^FI\d{8}$/,
  FR: /^FR[0-9A-Z]{2}\d{9}$/,
  HR: /^HR\d{11}$/,
  HU: /^HU\d{8}$/,
  IE: /^IE(\d{7}[A-Z]{1,2}|\d[A-Z+*]\d{5}[A-Z])$/,
  IT: /^IT\d{11}$/,
  LT: /^LT(\d{9}|\d{12})$/,
  LU: /^LU\d{8}$/,
  LV: /^LV\d{11}$/,
  MT: /^MT\d{8}$/,
  NL: /^NL\d{9}B\d{2}$/,
  PL: /^PL\d{10}$/,
  PT: /^PT\d{9}$/,
  RO: /^RO\d{2,10}$/,
  SE: /^SE\d{12}$/,
  SI: /^SI\d{8}$/,
  SK: /^SK\d{10}$/,
  XI: /^XI(\d{9}|\d{12}|GD\d{3}|HA\d{3})$/,
});

const USER_AGENT = "eu-vat-siret-peppol-mcp/1.0 (+https://certivat.oriancy.com)";

export function normalizeVat(raw) {
  return String(raw || "").toUpperCase().replace(/[^A-Z0-9+*]/g, "");
}

export function isValidLuhn(digits) {
  const s = String(digits || "").replace(/\D/g, "");
  if (!s) return false;
  let sum = 0;
  let alt = false;
  for (let i = s.length - 1; i >= 0; i -= 1) {
    let n = Number(s[i]);
    if (alt) {
      n *= 2;
      if (n > 9) n -= 9;
    }
    sum += n;
    alt = !alt;
  }
  return sum % 10 === 0;
}

export function computeFrenchVatFromSiren(siren) {
  const clean = String(siren || "").replace(/\D/g, "");
  if (clean.length !== 9) return null;
  const key = (12 + 3 * (Number(clean) % 97)) % 97;
  return `FR${String(key).padStart(2, "0")}${clean}`;
}

export function validateVatSyntax(rawVat) {
  const normalized = normalizeVat(rawVat);
  const countryCode = normalized.slice(0, 2);
  const vatNumber = normalized.slice(2);
  const pattern = EU_VAT_PATTERNS[countryCode];
  if (!pattern) {
    return { valid: false, normalized, countryCode, vatNumber, reason: "UNSUPPORTED_EU_COUNTRY_PREFIX" };
  }
  if (!pattern.test(normalized)) {
    return { valid: false, normalized, countryCode, vatNumber, reason: "INVALID_VAT_FORMAT" };
  }
  if (countryCode === "FR" && /^\d{11}$/.test(vatNumber)) {
    const siren = vatNumber.slice(2);
    const expected = computeFrenchVatFromSiren(siren);
    if (expected !== normalized) {
      return { valid: false, normalized, countryCode, vatNumber, expected, reason: "INVALID_FRENCH_MOD97_KEY" };
    }
  }
  return { valid: true, normalized, countryCode, vatNumber, reason: "OK" };
}

export async function checkViesVat(rawVat, fetchImpl = fetch) {
  const syntax = validateVatSyntax(rawVat);
  if (!syntax.valid) return { ok: false, source: "SYNTAX_GUARD", ...syntax, liveValid: false };
  try {
    const res = await fetchImpl("https://ec.europa.eu/taxation_customs/vies/rest-api/check-vat-number", {
      method: "POST",
      headers: { "Content-Type": "application/json", "User-Agent": USER_AGENT },
      body: JSON.stringify({ countryCode: syntax.countryCode, vatNumber: syntax.vatNumber }),
      signal: AbortSignal.timeout(10_000),
    });
    const data = await res.json();
    return {
      ok: res.ok,
      source: "EC_VIES",
      normalized: syntax.normalized,
      countryCode: syntax.countryCode,
      liveValid: Boolean(data?.valid),
      name: data?.name || null,
      address: data?.address || null,
      requestDate: data?.requestDate || new Date().toISOString(),
    };
  } catch (err) {
    return { ok: false, source: "EC_VIES", normalized: syntax.normalized, liveValid: null, error: err?.message || String(err) };
  }
}

export async function checkFranceSirenAndBodacc(rawSirenOrSiret, fetchImpl = fetch) {
  const digits = String(rawSirenOrSiret || "").replace(/\D/g, "");
  const siren = digits.slice(0, 9);
  if (siren.length !== 9) return { ok: false, error: "INVALID_SIREN_LENGTH", siren };
  const luhnValid = isValidLuhn(siren);
  const derivedVat = computeFrenchVatFromSiren(siren);

  let insee = null;
  let bodacc = { insolvencyAlert: false, recentEvents: [] };
  try {
    const r = await fetchImpl(`https://recherche-entreprises.api.gouv.fr/search?q=${encodeURIComponent(siren)}&per_page=1`, {
      headers: { "User-Agent": USER_AGENT },
      signal: AbortSignal.timeout(10_000),
    });
    if (r.ok) {
      const json = await r.json();
      const hit = (json?.results || []).find((x) => x.siren === siren) || json?.results?.[0];
      if (hit) {
        insee = {
          siren: hit.siren,
          legalName: hit.nom_complet || hit.nom_raison_sociale || null,
          active: hit.etat_administratif === "A",
          etatAdministratif: hit.etat_administratif,
          nafCode: hit.activite_principale || null,
          headquartersSiret: hit.siege?.siret || null,
          city: hit.siege?.libelle_commune || null,
        };
      }
    }
  } catch (e) {
    insee = { error: e?.message || String(e) };
  }

  try {
    const where = encodeURIComponent(`registre like "${siren}" AND familleavis_lib="Procédures collectives"`);
    const b = await fetchImpl(`https://bodacc-datadila.opendatasoft.com/api/explore/v2.1/catalog/datasets/annonces-commerciales/records?where=${where}&limit=5&order_by=dateparution%20desc`, {
      headers: { "User-Agent": USER_AGENT },
      signal: AbortSignal.timeout(10_000),
    });
    if (b.ok) {
      const bj = await b.json();
      const events = (bj?.results || []).map((ev) => ({
        date: ev.dateparution || null,
        type: ev.typeavis_lib || ev.familleavis_lib || null,
        tribunal: ev.tribunal || null,
      }));
      bodacc = { insolvencyAlert: events.length > 0, recentEvents: events };
    }
  } catch (e) {
    bodacc = { insolvencyAlert: null, error: e?.message || String(e), recentEvents: [] };
  }

  return { ok: true, source: "INSEE_DINUM+DILA_BODACC", siren, luhnValid, derivedVat, insee, bodacc };
}

export async function checkPeppolReachability(query, fetchImpl = fetch) {
  const q = String(query || "").trim();
  if (!q) return { ok: false, error: "QUERY_REQUIRED" };
  try {
    const res = await fetchImpl(`https://directory.peppol.eu/search/1.0/json?q=${encodeURIComponent(q)}`, {
      headers: { "User-Agent": USER_AGENT },
      signal: AbortSignal.timeout(10_000),
    });
    const data = await res.json();
    const matches = (data?.matches || []).slice(0, 5).map((m) => ({
      participantId: m.participantID ? `${m.participantID.scheme}::${m.participantID.value}` : null,
      name: m.entities?.[0]?.name?.[0]?.name || null,
      countryCode: m.entities?.[0]?.countryCode || null,
      docTypesCount: (m.docTypes || []).length,
    }));
    return { ok: res.ok, source: "OPENPEPPOL_DIRECTORY", query: q, reachable: matches.length > 0, matchCount: matches.length, matches };
  } catch (err) {
    return { ok: false, source: "OPENPEPPOL_DIRECTORY", query: q, reachable: null, error: err?.message || String(err) };
  }
}

export async function verifyEuCompanyBundle({ vatNumber, siren, peppolQuery } = {}, fetchImpl = fetch) {
  const cleanVat = vatNumber ? normalizeVat(vatNumber) : null;
  const cleanSiren = siren ? String(siren).replace(/\D/g, "").slice(0, 9) : (cleanVat?.startsWith("FR") && cleanVat.length === 13 ? cleanVat.slice(4) : null);
  const [vies, france, peppol] = await Promise.all([
    cleanVat ? checkViesVat(cleanVat, fetchImpl) : Promise.resolve(null),
    cleanSiren ? checkFranceSirenAndBodacc(cleanSiren, fetchImpl) : Promise.resolve(null),
    (peppolQuery || cleanVat || cleanSiren) ? checkPeppolReachability(peppolQuery || cleanVat || cleanSiren, fetchImpl) : Promise.resolve(null),
  ]);

  let decision = "PASS";
  if (france?.bodacc?.insolvencyAlert === true || france?.insee?.active === false) decision = "BLOCK";
  else if (vies && vies.liveValid === false) decision = "REVIEW";

  const payload = {
    checkedAt: new Date().toISOString(),
    decision,
    vies,
    france,
    peppol,
  };
  const sha256Digest = crypto.createHash("sha256").update(JSON.stringify(payload)).digest("hex");
  return { ...payload, sha256Digest };
}
