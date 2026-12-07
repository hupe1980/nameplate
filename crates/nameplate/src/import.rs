//! `nameplate import` and `nameplate profile`: an ERP export checked offline.
//!
//! Without a register: what the profile reads from the file, which Bauarten it names, and
//! which rows it refuses and why. Whether a number, a place or a Bauart agrees with the
//! register is `nameplated import`'s question; the file-level answers are the same bytes
//! the server would give, because both stage through `nameplate_core::import`.

use std::fmt::Write as _;
use std::io::Read as _;
use std::path::Path;
use std::process::ExitCode;

use nameplate_core::Refusal;
use nameplate_core::import::read::MAX_FILE;
use nameplate_core::import::{Profile, propose, stage, summary};
use serde_json::{Value, json};

/// Read a file, at most `MAX_FILE` bytes.
fn read(path: &Path) -> Result<Vec<u8>, String> {
    let f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut bytes = Vec::new();
    f.take(MAX_FILE as u64 + 1).read_to_end(&mut bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() > MAX_FILE {
        return Err(format!("{}: eine Datei hat höchstens {} MiB", path.display(), MAX_FILE >> 20));
    }
    Ok(bytes)
}

/// A built-in name, or the path of a `.toml` file.
fn profile(arg: &str) -> Result<Profile, Refusal> {
    if let Some(p) = Profile::built_in(arg) {
        return Ok(p);
    }
    if Path::new(arg).extension().is_some_and(|x| x == "toml") {
        let bytes = read(Path::new(arg)).map_err(|m| Refusal::new("profile-unknown", "profile", m))?;
        let text = String::from_utf8(bytes)
            .map_err(|_| Refusal::new("profile-invalid", "profile", "Das Profil ist kein UTF-8."))?;
        return Profile::parse(&text);
    }
    Err(Refusal::new(
        "profile-unknown",
        "profile",
        format!(
            "Das Profil „{arg}“ gibt es nicht; eingebaut sind standard und sap-isu, sonst eine .toml-Datei."
        ),
    ))
}

fn refused(r: &Refusal, json: bool) -> ExitCode {
    if json {
        println!("{}", json!({"refused": {"code": r.code, "field": r.field, "message": r.message}}));
    } else {
        eprintln!("nameplate: {} ({})", r.message, r.code);
    }
    ExitCode::from(2)
}

/// `nameplate import <file> --profile <name|path>`.
pub fn check(file: &Path, name: &str, json: bool) -> ExitCode {
    let p = match profile(name) {
        Ok(p) => p,
        Err(r) => return refused(&r, json),
    };
    let bytes = match read(file) {
        Ok(b) => b,
        Err(m) => return refused(&Refusal::new("file-unreadable", "file", m), json),
    };
    let staged = match stage(&p, &bytes) {
        Ok(s) => s,
        Err(r) => return refused(&r, json),
    };
    let refused_rows = staged.total - staged.rows.len();
    let report = summary(&p, &staged);
    if json {
        println!("{report}");
    } else {
        print!("{}", text(&report));
    }
    if refused_rows > 0 { ExitCode::from(1) } else { ExitCode::SUCCESS }
}

fn text(r: &Value) -> String {
    let n = |v: &Value| zahl(v.as_u64().unwrap_or(0));
    let c = &r["counts"];
    let mut s = String::new();
    let _ = writeln!(
        s,
        "Profil {} ({}): {}\n  {} lesbar · {} abgewiesen",
        r["profile"]["name"].as_str().unwrap_or(""),
        r["profile"]["title"].as_str().unwrap_or(""),
        if c["rows"].as_u64() == Some(1) {
            "1 Zeile".to_owned()
        } else {
            format!("{} Zeilen", n(&c["rows"]))
        },
        n(&c["readable"]),
        n(&c["refused"])
    );
    let bauarten = r["bauarten"].as_array().map(Vec::as_slice).unwrap_or_default();
    if !bauarten.is_empty() {
        let _ = writeln!(s, "\nBauarten ({}):", bauarten.len());
        for b in bauarten.iter().take(20) {
            let _ = writeln!(
                s,
                "  {} {} · {}",
                b["flag"].as_str().unwrap_or(""),
                b["designation"].as_str().unwrap_or(""),
                b["row"].as_str().map_or_else(
                    || "ohne Zeile der Anlage 7: nur übernehmbar, wenn das Register die Bauart kennt"
                        .to_owned(),
                    |row| format!("Anlage 7 {row}")
                )
            );
        }
        if bauarten.len() > 20 {
            let _ = writeln!(s, "  … und {} weitere (--json zeigt alle)", bauarten.len() - 20);
        }
    }
    let groups = r["refusals"].as_array().map(Vec::as_slice).unwrap_or_default();
    if !groups.is_empty() {
        let _ = writeln!(s, "\nAbgewiesen, nach Grund:");
        for g in groups.iter().take(20) {
            let lines: Vec<String> = g["lines"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_u64)
                .map(|l| l.to_string())
                .collect();
            let more = if g["count"].as_u64().unwrap_or(0) > lines.len() as u64 { " …" } else { "" };
            let (column, value) = (g["column"].as_str().unwrap_or(""), g["value"].as_str().unwrap_or(""));
            let message = g["message"].as_str().unwrap_or("");
            // The value once: in the message when it names it, else after the column.
            let at = match (column.is_empty(), value.is_empty() || message.contains(value)) {
                (true, _) => String::new(),
                (false, true) => format!(" in {column}"),
                (false, false) => format!(" in {column} „{value}“"),
            };
            let _ = writeln!(
                s,
                "  {}× {}{at}: {} (Zeile {}{more})",
                n(&g["count"]),
                g["code"].as_str().unwrap_or(""),
                message,
                lines.join(", ")
            );
        }
        if groups.len() > 20 {
            let _ = writeln!(s, "  … und {} weitere Gründe (--json zeigt alle)", groups.len() - 20);
        }
    }
    let _ = writeln!(
        s,
        "\nOffline geprüft. Ob Nummern, Plätze und Bauarten zum Register passen, zeigt die Vorschau: nameplated import."
    );
    s
}

/// `nameplate profile <file>`: the proposal on stdout, what to do on stderr.
pub fn propose_profile(file: &Path) -> ExitCode {
    let bytes = match read(file) {
        Ok(b) => b,
        Err(m) => {
            eprintln!("nameplate: {m}");
            return ExitCode::from(2);
        }
    };
    let p = match propose(&bytes) {
        Ok(p) => p,
        Err(r) => {
            eprintln!("nameplate: {} ({})", r.message, r.code);
            return ExitCode::from(2);
        }
    };
    print!("{}", p.toml);
    let mut notes = Vec::new();
    for f in &p.missing {
        notes.push(format!("Pflichtfeld ohne Spalte: {} ({})", f.label(), f.as_str()));
    }
    for t in &p.tables {
        notes.push(format!("Codetabelle [codes.{t}] ausfüllen: jeder Wert ohne Eintrag wird abgewiesen"));
    }
    if !p.unplaced.is_empty() {
        notes.push(format!("Nicht gelesen (bleibt außen vor): {}", p.unplaced.join(", ")));
    }
    if !notes.is_empty() {
        eprintln!();
        for n in notes {
            eprintln!("· {n}");
        }
    }
    eprintln!("\nSpeichern, prüfen, dann: nameplate import <datei> --profile <profil.toml>");
    ExitCode::SUCCESS
}

/// A number as a German reader writes it: 53.464.
fn zahl(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    out
}
