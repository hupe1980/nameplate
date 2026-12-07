//! `nameplate`: the rule on the command line.
//!
//! Every subcommand builds a `nameplate.rule/1` request and prints the answer: the
//! Herleitung as German text, or with `--json` the contract's bytes, identical to what
//! the browser module returns. `nameplate rule` reads a request from stdin.
//! `nameplate import` checks an ERP export offline, `nameplate profile` drafts a profile
//! for one ([`import`]).

mod import;

use std::fmt::Write as _;
use std::io::{IsTerminal, Read, Write};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use serde_json::{Map, Value, json};

#[derive(Parser)]
#[command(name = "nameplate", version, about = "Die Eichfrist, mit Herleitung. Der Stichprobenplan für ein Los.", long_about = None)]
struct Cli {
    #[command(subcommand)]
    cmd: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Eichfrist eines Geräts mit Herleitung: `nameplate eichfrist 6.3 M19`
    Eichfrist(EichfristArgs),
    /// Kann dieses Los per Stichprobe gerettet werden, bis wann, mit welchem Plan?
    Stichprobe(StichprobeArgs),
    /// Eine bundeseinheitliche Losnummer lesen: `nameplate losnummer "E19 00057 03-01"`
    Losnummer {
        /// Die Losnummer.
        value: String,
        /// Die Antwort als JSON (nameplate.rule/1).
        #[arg(long)]
        json: bool,
    },
    /// Die Zeilen der Anlage 7, die nameplate führt.
    Anlage7 {
        /// Die Antwort als JSON (nameplate.rule/1).
        #[arg(long)]
        json: bool,
    },
    /// Die Quellen jedes Zitats: wo der Wortlaut steht, den der Regelwächter jede Woche prüft.
    Quellen {
        /// Die Antwort als JSON (nameplate.rule/1).
        #[arg(long)]
        json: bool,
    },
    /// Eine Anfrage nameplate.rule/1 von stdin beantworten (JSON hinein, JSON hinaus).
    Rule,
    /// Einen ERP-Export offline prüfen: was liest das Profil, was weist es ab?
    Import {
        /// Die Datei (CSV).
        file: std::path::PathBuf,
        /// Das Profil: standard, sap-isu oder eine .toml-Datei.
        #[arg(long, default_value = "standard")]
        profile: String,
        /// Die Antwort als JSON.
        #[arg(long)]
        json: bool,
    },
    /// Ein Profil für einen ERP-Export vorschlagen: TOML auf stdout, Hinweise auf stderr.
    Profile {
        /// Die Datei (CSV).
        file: std::path::PathBuf,
    },
}

#[derive(Args)]
struct EichfristArgs {
    /// Zeile der Anlage 7, z. B. 6.3 (`nameplate anlage7` listet sie).
    row: Option<String>,
    /// Kennzeichnung vom Typenschild: M19, DE-M19, 19 oder 2019.
    marking: Option<String>,
    /// Statt einer Zeile: Eichfrist aus einer PTB-Bauartzulassung bis 2014, in Jahren.
    #[arg(long, value_name = "JAHRE", conflicts_with = "row")]
    approval_years: Option<u8>,
    /// … oder in Monaten.
    #[arg(long, value_name = "MONATE", conflicts_with_all = ["row", "approval_years"])]
    approval_months: Option<u8>,
    /// Fundstelle der Bauartzulassung.
    #[arg(long, value_name = "TEXT")]
    approval: Option<String>,
    /// Geeicht am (JJJJ-MM-TT).
    #[arg(long, value_name = "DATUM", conflicts_with = "marking")]
    verified: Option<String>,
    /// Nachweislich in Verkehr gebracht am (JJJJ-MM-TT).
    #[arg(long, value_name = "DATUM")]
    placed_on_market: Option<String>,
    /// Nachgeeicht am (JJJJ-MM-TT); braucht --previous-last-day.
    #[arg(long, value_name = "DATUM", requires = "previous_last_day")]
    reverified: Option<String>,
    /// Letzter Tag der vorigen Eichfrist (JJJJ-MM-TT).
    #[arg(long, value_name = "DATUM")]
    previous_last_day: Option<String>,
    /// Nach Ablauf nachweislich länger als ein Jahr nicht verwendet.
    #[arg(long)]
    unused_over_a_year: bool,
    /// Vorzeitiges Ende festgestellt am (JJJJ-MM-TT); braucht --ground.
    #[arg(long, value_name = "DATUM", requires = "ground")]
    early_end: Option<String>,
    /// Grund nach MessEG § 37 Abs. 2 Nr. 1–5.
    #[arg(long, value_name = "NR")]
    ground: Option<u8>,
    /// Eichung beantragt am (JJJJ-MM-TT), MessEG § 38.
    #[arg(long, value_name = "DATUM")]
    application: Option<String>,
    /// Behördliche Prüfung am (JJJJ-MM-TT).
    #[arg(long, value_name = "DATUM", requires = "application")]
    checked: Option<String>,
    /// Los bestanden: Prüfungen begonnen im Jahr; braucht --extended.
    #[arg(long, value_name = "JAHR", requires = "extended")]
    tests_began: Option<i16>,
    /// Verlängert um Jahre.
    #[arg(long, value_name = "JAHRE", requires = "tests_began")]
    extended: Option<u8>,
    /// Bescheid vom (JJJJ-MM-TT).
    #[arg(long, value_name = "DATUM")]
    bescheid: Option<String>,
    /// Losnummer.
    #[arg(long, value_name = "NR")]
    lot: Option<String>,
    /// Die Antwort als JSON (nameplate.rule/1).
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct StichprobeArgs {
    /// electricity-induction, electricity-electronic, zusatzeinrichtung, gas, wasser, waerme, waerme-teilgeraet
    #[arg(long, value_name = "GERÄT")]
    device: String,
    /// 4.1, 4.2 oder 4.3 (GM-VA SPV 4).
    #[arg(long, value_name = "KAT")]
    category: String,
    /// Anzahl der Geräte im Los.
    #[arg(long, value_name = "N")]
    size: u32,
    /// Kennzeichnungs- oder Eichjahre der Mitglieder, kommagetrennt: 2011,2012
    #[arg(long, value_name = "JAHRE", value_delimiter = ',', required = true)]
    years: Vec<i16>,
    /// Eichfrist in Jahren (Anlage 7).
    #[arg(long, value_name = "JAHRE")]
    period_years: u8,
    /// Wechsel pro Arbeitstag.
    #[arg(long, value_name = "N")]
    capacity_per_day: u32,
    /// Bundesland für die Feiertage: BW, BY, BE, … NW, … TH.
    #[arg(long, value_name = "LAND")]
    state: String,
    /// Summe früherer Verlängerungen in Jahren; braucht --last-day.
    #[arg(long, value_name = "JAHRE", default_value_t = 0)]
    prior_extension_years: u8,
    /// Aktuelles Fristende des Loses (JJJJ-MM-TT).
    #[arg(long, value_name = "DATUM")]
    last_day: Option<String>,
    /// Stichprobenanweisung: A, A2 oder B.
    #[arg(long, value_name = "PLAN")]
    plan: Option<String>,
    /// Kategorie 4.3: halbe statt volle Eichfrist.
    #[arg(long)]
    half: bool,
    /// Induktionszähler-Los nach PTB-Mitteilungen (3 Jahre Spreizung).
    #[arg(long)]
    ptb_lot: bool,
    /// Stichtag der Frage (JJJJ-MM-TT).
    #[arg(long, value_name = "DATUM")]
    stichtag: Option<String>,
    /// Die Antwort als JSON (nameplate.rule/1).
    #[arg(long)]
    json: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let (request, json) = match cli.cmd {
        Command::Rule => {
            let mut s = String::new();
            if std::io::stdin()
                .take(nameplate_core::rule::MAX_REQUEST as u64 + 1)
                .read_to_string(&mut s)
                .is_err()
            {
                eprintln!("nameplate: stdin ist kein UTF-8");
                return ExitCode::from(2);
            }
            let answer = nameplate_core::rule::answer(&s);
            let _ = std::io::stdout().write_all(answer.as_bytes());
            return if answer.contains(r#""refused":"#) { ExitCode::from(1) } else { ExitCode::SUCCESS };
        }
        Command::Import { file, profile, json } => return import::check(&file, &profile, json),
        Command::Profile { file } => return import::propose_profile(&file),
        Command::Eichfrist(a) => {
            let json = a.json;
            match eichfrist(a) {
                Ok(v) => (v, json),
                Err(m) => {
                    eprintln!("nameplate: {m}");
                    return ExitCode::from(2);
                }
            }
        }
        Command::Stichprobe(a) => {
            let json = a.json;
            (stichprobe(&a), json)
        }
        Command::Losnummer { value, json } => (json!({"op": "losnummer", "value": value}), json),
        Command::Anlage7 { json } => (json!({"op": "anlage7"}), json),
        Command::Quellen { json } => (json!({"op": "quellen"}), json),
    };
    let answer = nameplate_core::rule::answer(&request.to_string());
    let v: Value = serde_json::from_str(&answer).unwrap_or(Value::Null);
    if json {
        println!("{answer}");
    } else {
        print!("{}", text(&v));
    }
    if v.get("refused").is_some() { ExitCode::from(1) } else { ExitCode::SUCCESS }
}

fn eichfrist(a: EichfristArgs) -> Result<Value, String> {
    let mut r = Map::new();
    r.insert("op".into(), "eichfrist".into());
    if let Some(z) = a.row.clone() {
        r.insert("row".into(), z.into());
    }
    if a.approval_years.is_some() || a.approval_months.is_some() {
        let mut p = Map::new();
        if let Some(j) = a.approval_years {
            p.insert("years".into(), j.into());
        }
        if let Some(m) = a.approval_months {
            p.insert("months".into(), m.into());
        }
        p.insert("basis".into(), a.approval.clone().unwrap_or_default().into());
        r.insert("period".into(), p.into());
    }
    let start = if let Some(n) = a.reverified {
        json!({"reverified": {"on": n, "previous_last_day": a.previous_last_day, "unused_over_a_year": a.unused_over_a_year}})
    } else if let Some(g) = a.verified {
        json!({"verified": g})
    } else if let Some(i) = a.placed_on_market {
        json!({"placed_on_market": i})
    } else if let Some(k) = a.marking {
        json!({"marking": k})
    } else {
        return Err(
            "wie beginnt die Frist? Kennzeichnung (M19), --verified, --placed-on-market oder --reverified"
                .into(),
        );
    };
    r.insert("start".into(), start);
    if let Some(v) = a.early_end {
        r.insert("early_end".into(), json!({"on": v, "ground": a.ground}));
    }
    if let Some(an) = a.application {
        r.insert("application".into(), json!({"applied": an, "checked": a.checked}));
    }
    if let (Some(p), Some(j)) = (a.tests_began, a.extended) {
        r.insert(
            "extensions".into(),
            json!([{"tests_began": p, "years": j, "decided": a.bescheid, "lot": a.lot}]),
        );
    }
    Ok(Value::Object(r))
}

fn stichprobe(a: &StichprobeArgs) -> Value {
    json!({
        "op": "stichprobe", "device": a.device, "category": a.category, "size": a.size,
        "years": a.years, "period_years": a.period_years, "capacity_per_day": a.capacity_per_day, "state": a.state,
        "prior_extension_years": a.prior_extension_years, "last_day": a.last_day, "plan": a.plan,
        "extension": if a.half { Some("half") } else { None }, "ptb_lot": a.ptb_lot, "as_of": a.stichtag,
    })
}

/// The answer for a person: the headline, the Herleitung, the Regelstand.
fn text(v: &Value) -> String {
    let color = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    let (bold, from_steps, grey) = if color { ("\x1b[1m", "\x1b[0m", "\x1b[2m") } else { ("", "", "") };
    let mut out = String::new();
    if let Some(r) = v.get("refused") {
        let _ = writeln!(
            out,
            "{bold}Abgelehnt{from_steps} ({}): {}",
            r["code"].as_str().unwrap_or(""),
            r["message"].as_str().unwrap_or("")
        );
        return out;
    }
    if let Some(sources) = v.get("quellen").and_then(Value::as_array) {
        for q in sources {
            let n = q["citations"].as_array().map_or(0, Vec::len);
            let _ = writeln!(
                out,
                "{bold}{}{from_steps} · {n} {}{}\n  {}",
                q["title"].as_str().unwrap_or(""),
                if n == 1 { "Zitat" } else { "Zitate" },
                if q["sha256"].is_string() { " · PDF, per Prüfsumme" } else { "" },
                q["url"].as_str().unwrap_or("")
            );
        }
        return out;
    }
    if let Some(rows) = v.get("anlage7").and_then(Value::as_array) {
        for z in rows {
            let _ = writeln!(
                out,
                "{:<7} {:<16} {}",
                z["row"].as_str().unwrap_or(""),
                z["period"].as_str().unwrap_or(""),
                z["label"].as_str().unwrap_or("")
            );
        }
        return out;
    }
    let h = &v["derivation"];
    let _ = write!(out, "{bold}{}{from_steps}\n\nWarum?\n", h["summary"].as_str().unwrap_or(""));
    for (i, s) in h["steps"].as_array().into_iter().flatten().enumerate() {
        let inference = if s["inference"].as_bool() == Some(true) { " [Schluss]" } else { "" };
        let _ = write!(
            out,
            "{:>3}. {} → {bold}{}{from_steps}{inference}\n     {grey}{}: „{}“{from_steps}\n",
            i + 1,
            s["text"].as_str().unwrap_or(""),
            s["result"].as_str().unwrap_or(""),
            s["rule"].as_str().unwrap_or(""),
            s["quote"].as_str().unwrap_or("")
        );
    }
    let r = &h["rule_version"];
    let _ = write!(
        out,
        "\n{grey}Regelstand: nameplate {} · metering {} · MessEG {} · MessEV {} · GM-VA SPV {}{from_steps}\n",
        r["nameplate"].as_str().unwrap_or(""),
        r["metering"].as_str().unwrap_or(""),
        de(&r["MessEG"]),
        de(&r["MessEV"]),
        de(&r["GM-VA SPV"])
    );
    out
}

/// An ISO date as „31.12.2027".
fn de(v: &Value) -> String {
    let s = v.as_str().unwrap_or("");
    match (s.get(0..4), s.get(5..7), s.get(8..10)) {
        (Some(year), Some(month), Some(day)) => format!("{day}.{month}.{year}"),
        _ => s.to_owned(),
    }
}
