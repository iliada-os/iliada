//! Money, as on a Mac: "100 usd in eur", "$20 to £", "50 euros in
//! dollars", at the European Central Bank's reference rates of the day.
//!
//! The search service fetches the rates in the background and keeps them,
//! so typing never waits for the internet. Before the first fetch (or with
//! no internet ever), money is not converted.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The ECB's reference rates, against the euro, published each working day.
pub const URL: &str = "https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml";

/// How many of each currency one euro buys (EUR itself is 1), and the day.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rates {
    pub date: String,
    pub per_eur: HashMap<String, f64>,
}

/// Currencies by code, with the names and signs people type.
const NAMES: &[(&str, &[&str])] = &[
    ("EUR", &["eur", "euro", "euros", "€"]),
    ("USD", &["usd", "dollar", "dollars", "us dollar", "us dollars", "$"]),
    ("GBP", &["gbp", "pound", "pounds", "pound sterling", "sterling", "£"]),
    ("JPY", &["jpy", "yen", "¥"]),
    ("CHF", &["chf", "franc", "francs", "swiss franc", "swiss francs"]),
    ("CNY", &["cny", "yuan", "rmb", "renminbi"]),
    ("INR", &["inr", "rupee", "rupees", "₹"]),
    ("TRY", &["try", "lira", "turkish lira", "₺"]),
    ("KRW", &["krw", "won", "₩"]),
    ("ILS", &["ils", "shekel", "shekels", "₪"]),
    ("BRL", &["brl", "real", "reais"]),
    ("PLN", &["pln", "zloty", "złoty"]),
    ("CZK", &["czk", "koruna"]),
    ("HUF", &["huf", "forint"]),
    ("RON", &["ron", "leu", "lei"]),
    ("ZAR", &["zar", "rand"]),
    ("THB", &["thb", "baht"]),
    ("IDR", &["idr", "rupiah"]),
    ("MYR", &["myr", "ringgit"]),
    ("SEK", &["sek"]),
    ("NOK", &["nok"]),
    ("DKK", &["dkk"]),
    ("ISK", &["isk"]),
    ("AUD", &["aud"]),
    ("CAD", &["cad"]),
    ("NZD", &["nzd"]),
    ("HKD", &["hkd"]),
    ("SGD", &["sgd"]),
    ("MXN", &["mxn"]),
    ("PHP", &["php"]),
];

/// Signs written next to the amount ("$20", "20€").
const SIGNS: [char; 8] = ['$', '€', '£', '¥', '₹', '₺', '₩', '₪'];

fn code(word: &str) -> Option<&'static str> {
    let w = word.trim();
    NAMES.iter().find(|(_, names)| names.contains(&w)).map(|(c, _)| *c)
}

/// The rates in the ECB's XML (`<Cube currency='USD' rate='1.0812'/>`).
pub fn parse_ecb(xml: &str) -> Option<Rates> {
    let attr = |tag: &str, name: &str| -> Option<String> {
        let start = tag.find(&format!("{name}="))? + name.len() + 1;
        let quote = tag[start..].chars().next()?;
        let rest = &tag[start + quote.len_utf8()..];
        Some(rest[..rest.find(quote)?].to_owned())
    };
    let mut date = None;
    let mut per_eur = HashMap::from([("EUR".to_owned(), 1.0)]);
    for tag in xml.split("<Cube").skip(1) {
        let tag = &tag[..tag.find('>').unwrap_or(tag.len())];
        if let Some(t) = attr(tag, "time") {
            date = Some(t);
        }
        if let (Some(c), Some(r)) = (attr(tag, "currency"), attr(tag, "rate"))
            && let Ok(r) = r.parse::<f64>()
            && r > 0.0
        {
            per_eur.insert(c.to_uppercase(), r);
        }
    }
    (per_eur.len() > 1).then(|| Rates { date: date.unwrap_or_default(), per_eur })
}

pub fn cache_path() -> Option<PathBuf> {
    crate::cache_dir().map(|d| d.join("search-currency.json"))
}

pub fn load(path: &Path) -> Option<Rates> {
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok())
}

pub fn save(path: &Path, rates: &Rates) {
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(b) = serde_json::to_vec(rates) {
        let _ = std::fs::write(path, b);
    }
}

/// Download today's rates (blocking; call off the main path).
pub fn fetch() -> anyhow::Result<Rates> {
    let out = std::process::Command::new("curl")
        .args(["--fail", "--silent", "--show-error", "--location", "--max-time", "20", URL])
        .stdin(std::process::Stdio::null())
        .output()?;
    anyhow::ensure!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr).trim());
    parse_ecb(&String::from_utf8_lossy(&out.stdout)).ok_or_else(|| anyhow::anyhow!("no rates in the answer"))
}

/// "100 usd in eur": (what is shown, what Enter copies), when `q` converts
/// money between two currencies the rates know.
pub fn answer(q: &str, rates: &Rates) -> Option<(String, String)> {
    let q = q.trim().to_lowercase();
    let (left, to) = [" in ", " to ", " as ", " = "].iter().find_map(|sep| q.rsplit_once(sep))?;
    let to = code(to)?;
    let left = left.trim();
    // The amount, and the currency before or after it ("$20", "20 usd", "usd").
    let is_amount = |c: char| c.is_ascii_digit() || c == '.' || c == ',' || c == ' ';
    let (amount, from) = if let Some(rest) = left.strip_prefix(SIGNS) {
        (rest, &left[..left.len() - rest.len()])
    } else {
        let split = left.find(|c: char| !is_amount(c)).unwrap_or(left.len());
        let (amount, from) = left.split_at(split);
        (amount, from)
    };
    let from = code(from)?;
    let amount = amount.replace([',', ' '], "");
    let v: f64 = if amount.is_empty() { 1.0 } else { amount.parse().ok()? };
    let r = v / rates.per_eur.get(from)? * rates.per_eur.get(to)?;
    let copy = format!("{r:.2}");
    Some((format!("= {} {to}", grouped(&copy)), copy))
}

/// "1234567.80" as "1,234,567.80".
fn grouped(s: &str) -> String {
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    let (sign, digits) = int.strip_prefix('-').map_or(("", int), |d| ("-", d));
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if frac.is_empty() { format!("{sign}{out}") } else { format!("{sign}{out}.{frac}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
        <gesmes:Envelope><Cube><Cube time='2026-12-15'>\
        <Cube currency='USD' rate='1.2500'/><Cube currency='GBP' rate='0.8000'/>\
        <Cube currency='JPY' rate='160.00'/></Cube></Cube></gesmes:Envelope>";

    fn rates() -> Rates {
        parse_ecb(XML).unwrap()
    }

    fn a(q: &str) -> Option<String> {
        answer(q, &rates()).map(|(shown, _)| shown)
    }

    #[test]
    fn reads_the_ecbs_rates() {
        let r = rates();
        assert_eq!(r.date, "2026-12-15");
        assert_eq!(r.per_eur["USD"], 1.25);
        assert_eq!(r.per_eur["EUR"], 1.0);
        assert!(parse_ecb("<html>not rates</html>").is_none());
    }

    #[test]
    fn converts_money_as_people_type_it() {
        assert_eq!(a("100 usd in eur").as_deref(), Some("= 80.00 EUR"));
        assert_eq!(a("100 USD to EUR").as_deref(), Some("= 80.00 EUR"));
        assert_eq!(a("$20 to £").as_deref(), Some("= 12.80 GBP"));
        assert_eq!(a("50 euros in dollars").as_deref(), Some("= 62.50 USD"));
        assert_eq!(a("eur to usd").as_deref(), Some("= 1.25 USD"));
        assert_eq!(a("10,000 eur in yen").as_deref(), Some("= 1,600,000.00 JPY"));
        assert_eq!(answer("1 eur in usd", &rates()).map(|(_, c)| c).as_deref(), Some("1.25"));
    }

    #[test]
    fn leaves_other_questions_alone() {
        assert_eq!(a("5 km in miles"), None);
        assert_eq!(a("100 usd in chf"), None, "no CHF rate known");
        assert_eq!(a("songs in usd"), None);
        assert_eq!(a("100 eur"), None);
    }

    #[test]
    fn keeps_the_rates() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("rates.json");
        save(&p, &rates());
        assert_eq!(load(&p), Some(rates()));
    }
}
