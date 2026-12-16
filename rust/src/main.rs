#![forbid(unsafe_code)]

use serde::Serialize;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::io::{self, BufRead, BufReader, ErrorKind, Write};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const USER_AGENT: &str = "eu-vat-siret-peppol-mcp/1.0 (+https://certivat.oriancy.com)";

const HELP_TEXT: &str = r#"eu-vat-siret-peppol-mcp v1.0.0 (MIT)
Commands:
  node bin/cli.mjs syntax FR81775670417
  node bin/cli.mjs vat FR81775670417
  node bin/cli.mjs siren 424761419
  node bin/cli.mjs peppol BE0202239951
  node bin/cli.mjs company --vat FR22424761419 --siren 424761419
  node bin/cli.mjs --mcp   # Start JSON-RPC 2.0 MCP stdio server (Claude / Cursor / n8n)

Live Web Checker: https://certivat.oriancy.com/check"#;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VatSyntaxResult {
    pub valid: bool,
    pub normalized: String,
    pub country_code: String,
    pub vat_number: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    pub reason: &'static str,
}

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

impl HttpResponse {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

pub trait HttpClient {
    fn request(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&str>,
        timeout_secs: u64,
    ) -> Result<HttpResponse, String>;
}

pub struct CurlHttpClient;

impl CurlHttpClient {
    fn run_curl(
        program: &str,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&str>,
        timeout_secs: u64,
    ) -> io::Result<std::process::Output> {
        let mut cmd = Command::new(program);
        cmd.arg("--silent")
            .arg("--show-error")
            .arg("--location")
            .arg("--proto")
            .arg("=https,http")
            .arg("--max-time")
            .arg(timeout_secs.to_string())
            .arg("--request")
            .arg(method);

        for (k, v) in headers {
            cmd.arg("--header").arg(format!("{k}: {v}"));
        }

        if let Some(payload) = body {
            cmd.arg("--data-raw").arg(payload);
        }

        cmd.arg("-w").arg("\n%{http_code}").arg("--").arg(url);
        cmd.output()
    }
}

impl HttpClient for CurlHttpClient {
    fn request(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&str>,
        timeout_secs: u64,
    ) -> Result<HttpResponse, String> {
        let output = match Self::run_curl("curl", method, url, headers, body, timeout_secs) {
            Ok(out) => out,
            Err(err) if err.kind() == ErrorKind::NotFound => {
                Self::run_curl("/usr/bin/curl", method, url, headers, body, timeout_secs)
                    .map_err(|e| format!("failed to execute curl: {e}"))?
            }
            Err(err) => return Err(format!("failed to execute curl: {err}")),
        };

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(if stderr.is_empty() {
                format!("curl exited with status {}", output.status)
            } else {
                stderr
            });
        }

        let raw = String::from_utf8_lossy(&output.stdout);
        let (resp_body, code_str) = raw
            .rsplit_once('\n')
            .ok_or_else(|| "unexpected curl output without HTTP status".to_string())?;
        let status = code_str
            .trim()
            .parse::<u16>()
            .map_err(|e| format!("invalid HTTP status code '{code_str}': {e}"))?;

        Ok(HttpResponse {
            status,
            body: resp_body.to_string(),
        })
    }
}

pub fn normalize_vat(raw: &str) -> String {
    raw.to_uppercase()
        .chars()
        .filter(|c| matches!(c, 'A'..='Z' | '0'..='9' | '+' | '*'))
        .collect()
}

pub fn is_valid_luhn(digits: &str) -> bool {
    let cleaned: Vec<u32> = digits
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|b| u32::from(b - b'0'))
        .collect();
    if cleaned.is_empty() {
        return false;
    }
    let mut sum = 0u32;
    let mut alt = false;
    for &digit in cleaned.iter().rev() {
        let mut n = digit;
        if alt {
            n *= 2;
            if n > 9 {
                n -= 9;
            }
        }
        sum += n;
        alt = !alt;
    }
    sum.is_multiple_of(10)
}

pub fn compute_french_vat_from_siren(siren: &str) -> Option<String> {
    let clean: String = siren.chars().filter(char::is_ascii_digit).collect();
    if clean.len() != 9 {
        return None;
    }
    let num: u64 = clean.parse().ok()?;
    let key = (12 + 3 * (num % 97)) % 97;
    Some(format!("FR{key:02}{clean}"))
}

fn all_digits(bytes: &[u8]) -> bool {
    bytes.iter().all(u8::is_ascii_digit)
}

fn is_upper(byte: u8) -> bool {
    byte.is_ascii_uppercase()
}

fn is_alnum_upper(byte: u8) -> bool {
    byte.is_ascii_uppercase() || byte.is_ascii_digit()
}

fn match_eu_vat_pattern(country_code: &str, vat_number: &str) -> Option<bool> {
    let b = vat_number.as_bytes();
    let matched = match country_code {
        "AT" => b.len() == 9 && b[0] == b'U' && all_digits(&b[1..]),
        "BE" => b.len() == 10 && (b[0] == b'0' || b[0] == b'1') && all_digits(&b[1..]),
        "BG" => (9..=10).contains(&b.len()) && all_digits(b),
        "CY" => b.len() == 9 && all_digits(&b[..8]) && is_upper(b[8]),
        "CZ" => (8..=10).contains(&b.len()) && all_digits(b),
        "DE" | "EE" | "EL" | "PT" => b.len() == 9 && all_digits(b),
        "DK" | "FI" | "HU" | "LU" | "MT" | "SI" => b.len() == 8 && all_digits(b),
        "ES" => {
            b.len() == 9
                && is_alnum_upper(b[0])
                && all_digits(&b[1..8])
                && is_alnum_upper(b[8])
        }
        "FR" => {
            b.len() == 11
                && is_alnum_upper(b[0])
                && is_alnum_upper(b[1])
                && all_digits(&b[2..])
        }
        "HR" | "IT" | "LV" => b.len() == 11 && all_digits(b),
        "IE" => {
            let modern = (b.len() == 8 && all_digits(&b[..7]) && is_upper(b[7]))
                || (b.len() == 9 && all_digits(&b[..7]) && is_upper(b[7]) && is_upper(b[8]));
            let legacy = b.len() == 8
                && b[0].is_ascii_digit()
                && (is_upper(b[1]) || b[1] == b'+' || b[1] == b'*')
                && all_digits(&b[2..7])
                && is_upper(b[7]);
            modern || legacy
        }
        "LT" => (b.len() == 9 || b.len() == 12) && all_digits(b),
        "NL" => b.len() == 12 && all_digits(&b[..9]) && b[9] == b'B' && all_digits(&b[10..]),
        "PL" | "SK" => b.len() == 10 && all_digits(b),
        "RO" => (2..=10).contains(&b.len()) && all_digits(b),
        "SE" => b.len() == 12 && all_digits(b),
        "XI" => {
            ((b.len() == 9 || b.len() == 12) && all_digits(b))
                || (b.len() == 5
                    && (&b[..2] == b"GD" || &b[..2] == b"HA")
                    && all_digits(&b[2..]))
        }
        _ => return None,
    };
    Some(matched)
}

pub fn validate_vat_syntax(raw_vat: &str) -> VatSyntaxResult {
    let normalized = normalize_vat(raw_vat);
    let split = normalized.len().min(2);
    let country_code = normalized[..split].to_string();
    let vat_number = normalized[split..].to_string();

    let Some(pattern_ok) = match_eu_vat_pattern(&country_code, &vat_number) else {
        return VatSyntaxResult {
            valid: false,
            normalized,
            country_code,
            vat_number,
            expected: None,
            reason: "UNSUPPORTED_EU_COUNTRY_PREFIX",
        };
    };

    if !pattern_ok {
        return VatSyntaxResult {
            valid: false,
            normalized,
            country_code,
            vat_number,
            expected: None,
            reason: "INVALID_VAT_FORMAT",
        };
    }

    if country_code == "FR" && vat_number.len() == 11 && all_digits(vat_number.as_bytes()) {
        let siren = &vat_number[2..];
        let expected = compute_french_vat_from_siren(siren);
        if expected.as_deref() != Some(normalized.as_str()) {
            return VatSyntaxResult {
                valid: false,
                normalized,
                country_code,
                vat_number,
                expected,
                reason: "INVALID_FRENCH_MOD97_KEY",
            };
        }
    }

    VatSyntaxResult {
        valid: true,
        normalized,
        country_code,
        vat_number,
        expected: None,
        reason: "OK",
    }
}

fn format_iso_utc(secs: u64, millis: u32) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    // Howard Hinnant's civil-from-days algorithm
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };

    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

fn iso_now() -> String {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format_iso_utc(dur.as_secs(), dur.subsec_millis())
}

fn encode_uri_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric()
            || matches!(b, b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')')
        {
            out.push(char::from(b));
        } else {
            let _ = write!(&mut out, "%{b:02X}");
        }
    }
    out
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn is_js_truthy(val: &Value) -> bool {
    match val {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn js_or_null(val: Option<&Value>) -> Value {
    match val {
        Some(v) if is_js_truthy(v) => v.clone(),
        _ => Value::Null,
    }
}

fn js_first_truthy_or_null(a: Option<&Value>, b: Option<&Value>) -> Value {
    if let Some(v) = a {
        if is_js_truthy(v) {
            return v.clone();
        }
    }
    js_or_null(b)
}

fn js_display_opt(val: Option<&Value>) -> String {
    match val {
        None => "undefined".to_string(),
        Some(Value::Null) => "null".to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(other) => other.to_string(),
    }
}

fn js_arg_string(val: Option<&Value>) -> String {
    match val {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(other) => other.to_string(),
    }
}

pub fn check_vies_vat(raw_vat: &str, client: &dyn HttpClient) -> Value {
    let syntax = validate_vat_syntax(raw_vat);
    if !syntax.valid {
        let mut obj = Map::new();
        obj.insert("ok".to_string(), Value::Bool(false));
        obj.insert("source".to_string(), json!("SYNTAX_GUARD"));
        obj.insert("valid".to_string(), Value::Bool(syntax.valid));
        obj.insert("normalized".to_string(), json!(syntax.normalized));
        obj.insert("countryCode".to_string(), json!(syntax.country_code));
        obj.insert("vatNumber".to_string(), json!(syntax.vat_number));
        if let Some(exp) = syntax.expected {
            obj.insert("expected".to_string(), json!(exp));
        }
        obj.insert("reason".to_string(), json!(syntax.reason));
        obj.insert("liveValid".to_string(), Value::Bool(false));
        return Value::Object(obj);
    }

    let body = serde_json::to_string(&json!({
        "countryCode": syntax.country_code,
        "vatNumber": syntax.vat_number,
    }))
    .unwrap_or_default();

    let headers = [
        ("Content-Type", "application/json"),
        ("User-Agent", USER_AGENT),
    ];

    match client
        .request(
            "POST",
            "https://ec.europa.eu/taxation_customs/vies/rest-api/check-vat-number",
            &headers,
            Some(&body),
            10,
        )
        .and_then(|res| {
            let data: Value = serde_json::from_str(&res.body)
                .map_err(|e| format!("invalid JSON from EC VIES: {e}"))?;
            Ok((res.ok(), data))
        }) {
        Ok((ok, data)) => {
            let live_valid = data.get("valid").is_some_and(is_js_truthy);
            let name = js_or_null(data.get("name"));
            let address = js_or_null(data.get("address"));
            let request_date = match data.get("requestDate") {
                Some(v) if is_js_truthy(v) => v.clone(),
                _ => Value::String(iso_now()),
            };
            json!({
                "ok": ok,
                "source": "EC_VIES",
                "normalized": syntax.normalized,
                "countryCode": syntax.country_code,
                "liveValid": live_valid,
                "name": name,
                "address": address,
                "requestDate": request_date,
            })
        }
        Err(err) => json!({
            "ok": false,
            "source": "EC_VIES",
            "normalized": syntax.normalized,
            "liveValid": Value::Null,
            "error": err,
        }),
    }
}

pub fn check_france_siren_and_bodacc(raw_siren_or_siret: &str, client: &dyn HttpClient) -> Value {
    let digits: String = raw_siren_or_siret
        .chars()
        .filter(char::is_ascii_digit)
        .collect();
    let siren: String = digits.chars().take(9).collect();
    if siren.len() != 9 {
        return json!({
            "ok": false,
            "error": "INVALID_SIREN_LENGTH",
            "siren": siren,
        });
    }

    let luhn_valid = is_valid_luhn(&siren);
    let derived_vat = compute_french_vat_from_siren(&siren);
    let headers = [("User-Agent", USER_AGENT)];

    let mut insee = Value::Null;
    let insee_url = format!(
        "https://recherche-entreprises.api.gouv.fr/search?q={}&per_page=1",
        encode_uri_component(&siren)
    );
    match client.request("GET", &insee_url, &headers, None, 10) {
        Ok(res) if res.ok() => match serde_json::from_str::<Value>(&res.body) {
            Ok(parsed) => {
                let results = parsed.get("results").and_then(Value::as_array);
                let hit = results.and_then(|arr| {
                    arr.iter()
                        .find(|x| x.get("siren").and_then(Value::as_str) == Some(siren.as_str()))
                        .or_else(|| arr.first())
                });
                if let Some(h) = hit {
                    let siege = h.get("siege");
                    let etat = h.get("etat_administratif");
                    insee = json!({
                        "siren": h.get("siren").cloned().unwrap_or(Value::Null),
                        "legalName": js_first_truthy_or_null(h.get("nom_complet"), h.get("nom_raison_sociale")),
                        "active": etat.and_then(Value::as_str) == Some("A"),
                        "etatAdministratif": etat.cloned().unwrap_or(Value::Null),
                        "nafCode": js_or_null(h.get("activite_principale")),
                        "headquartersSiret": js_or_null(siege.and_then(|s| s.get("siret"))),
                        "city": js_or_null(siege.and_then(|s| s.get("libelle_commune"))),
                    });
                }
            }
            Err(err) => {
                insee = json!({ "error": format!("invalid JSON from INSEE: {err}") });
            }
        },
        Ok(_) => {}
        Err(err) => {
            insee = json!({ "error": err });
        }
    }

    let mut bodacc = json!({
        "insolvencyAlert": false,
        "recentEvents": [],
    });
    let where_clause = format!(
        "registre like \"{siren}\" AND familleavis_lib=\"Procédures collectives\""
    );
    let bodacc_url = format!(
        "https://bodacc-datadila.opendatasoft.com/api/explore/v2.1/catalog/datasets/annonces-commerciales/records?where={}&limit=5&order_by=dateparution%20desc",
        encode_uri_component(&where_clause)
    );
    match client.request("GET", &bodacc_url, &headers, None, 10) {
        Ok(res) if res.ok() => match serde_json::from_str::<Value>(&res.body) {
            Ok(parsed) => {
                let events: Vec<Value> = parsed
                    .get("results")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .map(|ev| {
                                json!({
                                    "date": js_or_null(ev.get("dateparution")),
                                    "type": js_first_truthy_or_null(ev.get("typeavis_lib"), ev.get("familleavis_lib")),
                                    "tribunal": js_or_null(ev.get("tribunal")),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                bodacc = json!({
                    "insolvencyAlert": !events.is_empty(),
                    "recentEvents": events,
                });
            }
            Err(err) => {
                bodacc = json!({
                    "insolvencyAlert": Value::Null,
                    "error": format!("invalid JSON from BODACC: {err}"),
                    "recentEvents": [],
                });
            }
        },
        Ok(_) => {}
        Err(err) => {
            bodacc = json!({
                "insolvencyAlert": Value::Null,
                "error": err,
                "recentEvents": [],
            });
        }
    }

    json!({
        "ok": true,
        "source": "INSEE_DINUM+DILA_BODACC",
        "siren": siren,
        "luhnValid": luhn_valid,
        "derivedVat": derived_vat,
        "insee": insee,
        "bodacc": bodacc,
    })
}

pub fn check_peppol_reachability(query: &str, client: &dyn HttpClient) -> Value {
    let q = query.trim();
    if q.is_empty() {
        return json!({
            "ok": false,
            "error": "QUERY_REQUIRED",
        });
    }

    let url = format!(
        "https://directory.peppol.eu/search/1.0/json?q={}",
        encode_uri_component(q)
    );
    let headers = [("User-Agent", USER_AGENT)];

    match client.request("GET", &url, &headers, None, 10).and_then(|res| {
        let data: Value = serde_json::from_str(&res.body)
            .map_err(|e| format!("invalid JSON from OpenPeppol: {e}"))?;
        Ok((res.ok(), data))
    }) {
        Ok((ok, data)) => {
            let matches: Vec<Value> = data
                .get("matches")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .take(5)
                        .map(|m| {
                            let participant_id = match m.get("participantID") {
                                Some(pid) if is_js_truthy(pid) => Value::String(format!(
                                    "{}::{}",
                                    js_display_opt(pid.get("scheme")),
                                    js_display_opt(pid.get("value"))
                                )),
                                _ => Value::Null,
                            };
                            let first_entity = m
                                .get("entities")
                                .and_then(Value::as_array)
                                .and_then(|e| e.first());
                            let name = js_or_null(
                                first_entity
                                    .and_then(|e| e.get("name"))
                                    .and_then(Value::as_array)
                                    .and_then(|n| n.first())
                                    .and_then(|n| n.get("name")),
                            );
                            let country_code =
                                js_or_null(first_entity.and_then(|e| e.get("countryCode")));
                            let doc_types_count = m
                                .get("docTypes")
                                .and_then(Value::as_array)
                                .map_or(0, Vec::len);
                            json!({
                                "participantId": participant_id,
                                "name": name,
                                "countryCode": country_code,
                                "docTypesCount": doc_types_count,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            json!({
                "ok": ok,
                "source": "OPENPEPPOL_DIRECTORY",
                "query": q,
                "reachable": !matches.is_empty(),
                "matchCount": matches.len(),
                "matches": matches,
            })
        }
        Err(err) => json!({
            "ok": false,
            "source": "OPENPEPPOL_DIRECTORY",
            "query": q,
            "reachable": Value::Null,
            "error": err,
        }),
    }
}

pub fn verify_eu_company_bundle(
    vat_number: Option<&str>,
    siren: Option<&str>,
    peppol_query: Option<&str>,
    client: &(dyn HttpClient + Sync),
) -> Value {
    let clean_vat = vat_number
        .filter(|s| !s.is_empty())
        .map(normalize_vat);

    let clean_siren = if let Some(s) = siren.filter(|s| !s.is_empty()) {
        let digits: String = s.chars().filter(char::is_ascii_digit).take(9).collect();
        Some(digits)
    } else if let Some(ref vat) = clean_vat {
        if vat.starts_with("FR") && vat.len() == 13 {
            Some(vat[4..].to_string())
        } else {
            None
        }
    } else {
        None
    };

    let peppol_target = peppol_query
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| clean_vat.clone().filter(|s| !s.is_empty()))
        .or_else(|| clean_siren.clone().filter(|s| !s.is_empty()));

    let (vies, france, peppol) = std::thread::scope(|scope| {
        let vies_handle = scope.spawn(|| {
            clean_vat
                .as_deref()
                .map_or(Value::Null, |v| check_vies_vat(v, client))
        });
        let france_handle = scope.spawn(|| {
            clean_siren
                .as_deref()
                .map_or(Value::Null, |s| check_france_siren_and_bodacc(s, client))
        });
        let peppol_handle = scope.spawn(|| {
            peppol_target
                .as_deref()
                .map_or(Value::Null, |q| check_peppol_reachability(q, client))
        });

        (
            vies_handle.join().unwrap_or(Value::Null),
            france_handle.join().unwrap_or(Value::Null),
            peppol_handle.join().unwrap_or(Value::Null),
        )
    });

    let bodacc_alert = france
        .get("bodacc")
        .and_then(|b| b.get("insolvencyAlert"))
        .and_then(Value::as_bool)
        == Some(true);
    let insee_inactive = france
        .get("insee")
        .and_then(|i| i.get("active"))
        .and_then(Value::as_bool)
        == Some(false);
    let vies_invalid = !vies.is_null()
        && vies.get("liveValid").and_then(Value::as_bool) == Some(false);

    let decision = if bodacc_alert || insee_inactive {
        "BLOCK"
    } else if vies_invalid {
        "REVIEW"
    } else {
        "PASS"
    };

    let checked_at = iso_now();
    let payload = json!({
        "checkedAt": checked_at,
        "decision": decision,
        "vies": vies,
        "france": france,
        "peppol": peppol,
    });
    let payload_serialized = serde_json::to_string(&payload).unwrap_or_default();
    let sha256_digest = sha256_hex(payload_serialized.as_bytes());

    let mut out = match payload {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    out.insert("sha256Digest".to_string(), Value::String(sha256_digest));
    Value::Object(out)
}

pub fn mcp_tools() -> Value {
    json!([
        {
            "name": "verify_eu_vat",
            "description": "Validate EU VAT syntax (27 EU+XI + French mod-97 key) and check live validity against the official European Commission VIES API.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "vatNumber": {
                        "type": "string",
                        "description": "EU VAT number, e.g. FR81775670417 or BE0202239951"
                    }
                },
                "required": ["vatNumber"]
            }
        },
        {
            "name": "verify_france_siren_bodacc",
            "description": "Verify a French company SIREN/SIRET against official INSEE/DINUM records and screen DILA BODACC for judicial insolvency alerts.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "siren": {
                        "type": "string",
                        "description": "9-digit SIREN or 14-digit SIRET"
                    }
                },
                "required": ["siren"]
            }
        },
        {
            "name": "check_peppol_reachability",
            "description": "Check whether a European B2B company or VAT/SIREN identifier is registered in the official OpenPeppol SMP Directory (Belgium 2026 / EU e-invoicing).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "VAT number, SIREN, BCE number, or company name"
                    }
                },
                "required": ["query"]
            }
        },
        {
            "name": "verify_eu_company_bundle",
            "description": "Run unified EU VAT (VIES) + France INSEE/BODACC + OpenPeppol check with PASS/REVIEW/BLOCK decision and SHA-256 audit digest.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "vatNumber": { "type": "string" },
                    "siren": { "type": "string" },
                    "peppolQuery": { "type": "string" }
                }
            }
        }
    ])
}

pub fn handle_mcp_request(req: &Value, client: &(dyn HttpClient + Sync)) -> Option<Value> {
    let id = req.get("id").cloned().unwrap_or(Value::Null);
    let method_val = req.get("method");
    let method = method_val.and_then(Value::as_str);

    match method {
        Some("initialize") => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": {
                    "name": "eu-vat-siret-peppol-mcp",
                    "version": "1.0.0"
                }
            }
        })),
        Some("notifications/initialized") => None,
        Some("tools/list") => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "tools": mcp_tools() }
        })),
        Some("tools/call") => {
            let params = req.get("params");
            let name_val = params.and_then(|p| p.get("name"));
            let args = params
                .and_then(|p| p.get("arguments"))
                .filter(|v| v.is_object());

            let data = match name_val.and_then(Value::as_str) {
                Some("verify_eu_vat") => {
                    let vat = js_arg_string(args.and_then(|a| a.get("vatNumber")));
                    check_vies_vat(&vat, client)
                }
                Some("verify_france_siren_bodacc") => {
                    let siren = js_arg_string(args.and_then(|a| a.get("siren")));
                    check_france_siren_and_bodacc(&siren, client)
                }
                Some("check_peppol_reachability") => {
                    let query = js_arg_string(args.and_then(|a| a.get("query")));
                    check_peppol_reachability(&query, client)
                }
                Some("verify_eu_company_bundle") => {
                    let vat = args
                        .and_then(|a| a.get("vatNumber"))
                        .filter(|v| is_js_truthy(v))
                        .map(|v| js_arg_string(Some(v)));
                    let siren = args
                        .and_then(|a| a.get("siren"))
                        .filter(|v| is_js_truthy(v))
                        .map(|v| js_arg_string(Some(v)));
                    let peppol = args
                        .and_then(|a| a.get("peppolQuery"))
                        .filter(|v| is_js_truthy(v))
                        .map(|v| js_arg_string(Some(v)));
                    verify_eu_company_bundle(
                        vat.as_deref(),
                        siren.as_deref(),
                        peppol.as_deref(),
                        client,
                    )
                }
                _ => {
                    return Some(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {
                            "code": -32601,
                            "message": format!("Unknown tool: {}", js_display_opt(name_val))
                        }
                    }));
                }
            };

            let text = serde_json::to_string_pretty(&data).unwrap_or_default();
            Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "content": [{ "type": "text", "text": text }]
                }
            }))
        }
        _ => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": -32601,
                "message": format!("Method not found: {}", js_display_opt(method_val))
            }
        })),
    }
}

fn start_mcp_stdio_server(client: &(dyn HttpClient + Sync)) {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let reader = BufReader::new(stdin.lock());

    for line in reader.lines() {
        let Ok(raw_line) = line else { break };
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(trimmed) {
            Ok(req) => {
                if let Some(res) = handle_mcp_request(&req, client) {
                    if let Ok(serialized) = serde_json::to_string(&res) {
                        let _ = writeln!(out, "{serialized}");
                        let _ = out.flush();
                    }
                }
            }
            Err(err) => {
                let err_resp = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": {
                        "code": -32700,
                        "message": err.to_string()
                    }
                });
                if let Ok(serialized) = serde_json::to_string(&err_resp) {
                    let _ = writeln!(out, "{serialized}");
                    let _ = out.flush();
                }
            }
        }
    }
}

fn print_pretty_json(val: &Value) {
    if let Ok(s) = serde_json::to_string_pretty(val) {
        println!("{s}");
    }
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let client = CurlHttpClient;

    if argv.iter().any(|a| a == "--mcp") || argv.first().map(String::as_str) == Some("mcp") {
        start_mcp_stdio_server(&client);
        return;
    }

    let cmd = argv.first().map_or("help", String::as_str);
    match cmd {
        "syntax" if argv.len() >= 2 => {
            if let Ok(val) = serde_json::to_value(validate_vat_syntax(&argv[1])) {
                print_pretty_json(&val);
            }
        }
        "vat" if argv.len() >= 2 => {
            print_pretty_json(&check_vies_vat(&argv[1], &client));
        }
        "siren" if argv.len() >= 2 => {
            print_pretty_json(&check_france_siren_and_bodacc(&argv[1], &client));
        }
        "peppol" if argv.len() >= 2 => {
            let query = argv[1..].join(" ");
            print_pretty_json(&check_peppol_reachability(&query, &client));
        }
        "company" => {
            let get_flag = |flag: &str| -> Option<&str> {
                argv.iter()
                    .position(|a| a == flag)
                    .and_then(|idx| argv.get(idx + 1))
                    .map(String::as_str)
            };
            let res = verify_eu_company_bundle(
                get_flag("--vat"),
                get_flag("--siren"),
                get_flag("--peppol"),
                &client,
            );
            print_pretty_json(&res);
        }
        _ => {
            println!("{HELP_TEXT}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockHttp<F>(F);

    impl<F> HttpClient for MockHttp<F>
    where
        F: Fn(&str, &str) -> Result<HttpResponse, String> + Sync,
    {
        fn request(
            &self,
            method: &str,
            url: &str,
            _headers: &[(&str, &str)],
            _body: Option<&str>,
            _timeout_secs: u64,
        ) -> Result<HttpResponse, String> {
            (self.0)(method, url)
        }
    }

    #[test]
    fn siren_luhn_and_french_mod97_and_eu27_xi_syntax() {
        assert!(is_valid_luhn("424761419"));
        assert!(!is_valid_luhn("424761418"));
        assert!(!is_valid_luhn(""));
        assert_eq!(
            compute_french_vat_from_siren("424761419").as_deref(),
            Some("FR22424761419")
        );
        assert_eq!(
            compute_french_vat_from_siren("775670417").as_deref(),
            Some("FR81775670417")
        );
        assert_eq!(compute_french_vat_from_siren("12345"), None);

        assert!(validate_vat_syntax("FR81775670417").valid);
        assert!(validate_vat_syntax("fr 81-775 670 417").valid);
        let bad_mod97 = validate_vat_syntax("FR00775670417");
        assert!(!bad_mod97.valid);
        assert_eq!(bad_mod97.reason, "INVALID_FRENCH_MOD97_KEY");
        assert_eq!(bad_mod97.expected.as_deref(), Some("FR81775670417"));

        let unsupported = validate_vat_syntax("US123456789");
        assert!(!unsupported.valid);
        assert_eq!(unsupported.reason, "UNSUPPORTED_EU_COUNTRY_PREFIX");

        let bad_fmt = validate_vat_syntax("DE123");
        assert!(!bad_fmt.valid);
        assert_eq!(bad_fmt.reason, "INVALID_VAT_FORMAT");

        let valid_samples = [
            "ATU12345678",
            "BE0202239951",
            "BG123456789",
            "BG1234567890",
            "CY12345678A",
            "CZ12345678",
            "CZ1234567890",
            "DE129274202",
            "DK12345678",
            "EE123456789",
            "EL123456789",
            "ESA1234567B",
            "FI12345678",
            "FR22424761419",
            "FRXX424761419",
            "HR12345678901",
            "HU12345678",
            "IE1234567A",
            "IE1234567AB",
            "IE1+23456A",
            "IE1*23456Z",
            "IT12345678901",
            "LT123456789",
            "LT123456789012",
            "LU12345678",
            "LV12345678901",
            "MT12345678",
            "NL123456789B01",
            "PL1234567890",
            "PT123456789",
            "RO12",
            "RO1234567890",
            "SE123456789012",
            "SI12345678",
            "SK1234567890",
            "XI123456789",
            "XI123456789012",
            "XIGD123",
            "XIHA456",
        ];
        for sample in valid_samples {
            let res = validate_vat_syntax(sample);
            assert!(res.valid, "expected valid VAT for {sample}, got {res:?}");
        }
    }

    #[test]
    fn company_bundle_blocks_on_bodacc_insolvency_with_sha256() {
        let client = MockHttp(|_method: &str, url: &str| {
            if url.contains("vies") {
                return Ok(HttpResponse {
                    status: 200,
                    body: r#"{"valid":true,"name":"ACME SAS","requestDate":"2026-12-16"}"#
                        .to_string(),
                });
            }
            if url.contains("recherche-entreprises") {
                return Ok(HttpResponse {
                    status: 200,
                    body: r#"{"results":[{"siren":"424761419","nom_complet":"OVH SAS","etat_administratif":"A","activite_principale":"63.11Z"}]}"#.to_string(),
                });
            }
            if url.contains("bodacc") {
                return Ok(HttpResponse {
                    status: 200,
                    body: r#"{"results":[{"dateparution":"2026-11-01","typeavis_lib":"Liquidation judiciaire","tribunal":"TC Lille"}]}"#.to_string(),
                });
            }
            if url.contains("peppol") {
                return Ok(HttpResponse {
                    status: 200,
                    body: r#"{"matches":[]}"#.to_string(),
                });
            }
            Ok(HttpResponse {
                status: 404,
                body: "{}".to_string(),
            })
        });

        let out = verify_eu_company_bundle(Some("FR22424761419"), Some("424761419"), None, &client);
        assert_eq!(out["decision"], "BLOCK");
        assert_eq!(out["france"]["bodacc"]["insolvencyAlert"], true);
        let digest = out["sha256Digest"].as_str().unwrap_or("");
        assert_eq!(digest.len(), 64);
        assert!(digest.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    }

    #[test]
    fn mcp_handler_initialize_tools_list_and_call() {
        let client = MockHttp(|_method: &str, _url: &str| {
            Ok(HttpResponse {
                status: 200,
                body: r#"{"valid":true,"name":"PROXIMUS SA"}"#.to_string(),
            })
        });

        let init = handle_mcp_request(
            &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize"}),
            &client,
        )
        .expect("initialize response");
        assert_eq!(
            init["result"]["serverInfo"]["name"],
            "eu-vat-siret-peppol-mcp"
        );

        let notif = handle_mcp_request(
            &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            &client,
        );
        assert!(notif.is_none());

        let list = handle_mcp_request(
            &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
            &client,
        )
        .expect("tools/list response");
        assert_eq!(list["result"]["tools"].as_array().map(Vec::len), Some(4));

        let call = handle_mcp_request(
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "verify_eu_vat",
                    "arguments": { "vatNumber": "BE0202239951" }
                }
            }),
            &client,
        )
        .expect("tools/call response");
        let text = call["result"]["content"][0]["text"]
            .as_str()
            .expect("content text");
        let parsed: Value = serde_json::from_str(text).expect("valid JSON text");
        assert_eq!(parsed["liveValid"], true);
        assert_eq!(parsed["normalized"], "BE0202239951");

        let unknown_tool = handle_mcp_request(
            &json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": { "name": "nope", "arguments": {} }
            }),
            &client,
        )
        .expect("unknown tool error");
        assert_eq!(unknown_tool["error"]["code"], -32601);
        assert_eq!(unknown_tool["error"]["message"], "Unknown tool: nope");

        let unknown_method = handle_mcp_request(
            &json!({"jsonrpc": "2.0", "id": 5, "method": "foo/bar"}),
            &client,
        )
        .expect("unknown method error");
        assert_eq!(unknown_method["error"]["code"], -32601);
        assert_eq!(
            unknown_method["error"]["message"],
            "Method not found: foo/bar"
        );
    }

    #[test]
    fn iso_utc_formatting_matches_known_timestamps() {
        assert_eq!(format_iso_utc(0, 0), "1970-01-01T00:00:00.000Z");
        assert_eq!(format_iso_utc(951_782_400, 42), "2000-02-29T00:00:00.042Z");
        assert_eq!(
            format_iso_utc(1_709_164_800, 999),
            "2024-02-29T00:00:00.999Z"
        );
        assert_eq!(
            format_iso_utc(1_797_436_800, 123),
            "2026-12-16T16:00:00.123Z"
        );
    }

    #[test]
    fn encode_uri_component_matches_js() {
        assert_eq!(
            encode_uri_component("registre like \"424761419\" AND familleavis_lib=\"Procédures collectives\""),
            "registre%20like%20%22424761419%22%20AND%20familleavis_lib%3D%22Proc%C3%A9dures%20collectives%22"
        );
    }
}
