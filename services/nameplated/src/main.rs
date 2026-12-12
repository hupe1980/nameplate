//! `nameplated`: the register's admin commands and its desk.
//!
//! Commands and flags are English, what they print is German, `--json` answers with
//! English keys. Exit codes: 0 answered, 1 refused, 2 usage, 3 store unavailable.
//!
//! Connections are settings, never flags, so a password stays out of `ps` and the shell
//! history: `NAMEPLATE_DATABASE_URL` (the runtime role) and `NAMEPLATE_OWNER_URL` (the
//! owner, for `schema` only), each also as `…_FILE`. `serve` runs on the service shell
//! (`nameplate-service`): `NAMEPLATE_HTTP_BIND`, `NAMEPLATE_OPS_BIND`, `NAMEPLATE_LOG`, and
//! for the webhook `NAMEPLATE_WEBHOOK_URL` with `NAMEPLATE_WEBHOOK_SECRET` (or `…_FILE`).

use std::io::Read as _;
use std::net::SocketAddr;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use jiff::Timestamp;
use jiff::civil::Date;
use nameplate_core::derivation::de;
use nameplate_core::register::ids::PlaceKey;
use nameplate_core::register::parse_batch;
use nameplate_service::desk::Desk;
use nameplate_service::health::Readiness;
use nameplate_service::serve::{self, Server};
use nameplate_service::shutdown::Shutdown;
use nameplate_service::{config, database, telemetry};
use nameplated::api::{self, Api};
use nameplated::import::{self, Profiles};
use nameplated::musterstadt::{self, Plan};
use nameplated::store::{Error, Store};
use serde_json::json;

#[derive(Parser)]
#[command(name = "nameplated", version, about = "Das Register: Fakten, Eichfristen, Schreibtisch")]
struct Cli {
    /// Answer as JSON.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Apply the schema to an empty database (owner role).
    Schema,
    /// Generate Stadtwerke Musterstadt and load it into an empty register.
    Seed {
        /// ×1 is 48,000 devices.
        #[arg(long, default_value_t = 1)]
        scale: u32,
        /// The generator's seed: the same seed gives the same estate.
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// The Stichtag the estate is generated up to (default: today).
        #[arg(long)]
        on: Option<Date>,
        /// Write the estate as an ERP export (profile `standard`) to this file instead of
        /// loading it; needs no database.
        #[arg(long, value_name = "FILE")]
        export: Option<std::path::PathBuf>,
        /// Also write fieldlink's `sites.csv`: an invented address in Musterstadt for every
        /// building and every place without one (nameplate keeps no addresses).
        #[arg(long, value_name = "FILE")]
        sites: Option<std::path::PathBuf>,
        /// A register that already holds facts is left as it is, and that is no error: for a
        /// demo that starts again.
        #[arg(long)]
        once: bool,
    },
    /// Compare an ERP export with the register; `--commit` records it.
    Import {
        /// The export: a CSV file.
        file: std::path::PathBuf,
        /// The profile: `standard`, `sap-isu`, a name from NAMEPLATE_PROFILE_DIR, or a .toml file.
        #[arg(long, default_value = "standard")]
        profile: String,
        /// Record what the preview shows.
        #[arg(long, requires = "by")]
        commit: bool,
        /// Who commits: a handle, not a name.
        #[arg(long)]
        by: Option<String>,
        /// The day a receipt without a date gets (default: today in Berlin).
        #[arg(long)]
        on: Option<Date>,
    },
    /// Record facts (nameplate.fact/1) from stdin: one, or an array of at most 10,000.
    Record,
    /// A device by any identity.
    Device {
        /// Any identity: id, device number, FLAG + serial, DIN 43863-5 number, external id.
        key: String,
        /// The Stichtag (default: today in Berlin).
        #[arg(long)]
        on: Option<Date>,
        /// The Kenntnisstand: what the register knew then (default: everything).
        #[arg(long)]
        known_at: Option<Timestamp>,
    },
    /// What is installed at a place.
    Place {
        /// A MeLo-ID or a site key.
        key: String,
        /// The Stichtag (default: today in Berlin).
        #[arg(long)]
        on: Option<Date>,
        /// The Kenntnisstand: what the register knew then (default: everything).
        #[arg(long)]
        known_at: Option<Timestamp>,
    },
    /// The devices matching a query, by due day: `find 'sparte:gas frist:2027 ist:eingebaut'`.
    Find {
        /// The query (see the docs: Abfragen); empty: every device on the books.
        #[arg(default_value = "")]
        query: String,
        /// The Stichtag (default: today in Berlin).
        #[arg(long)]
        on: Option<Date>,
        /// Continue with the `next_cursor` of the previous page of the same query.
        #[arg(long)]
        cursor: Option<String>,
        /// Devices per page (1–500).
        #[arg(long, default_value_t = 50)]
        limit: u32,
    },
    /// The Befunde: what someone must act on, gravest first.
    Findings {
        /// The Stichtag (default: today in Berlin).
        #[arg(long)]
        on: Option<Date>,
    },
    /// Fristen per Bauart and year.
    Horizon {
        /// The Stichtag (default: today in Berlin).
        #[arg(long)]
        on: Option<Date>,
        /// The last year shown.
        #[arg(long)]
        to: Option<i16>,
    },
    /// Every plan: drafts, committed and withdrawn.
    Plans,
    /// One plan: preview, save, show, commit, withdraw.
    Plan {
        #[command(subcommand)]
        action: PlanAction,
    },
    /// Candidate lots for a Stichprobe, the latest safe start first.
    Lots {
        /// The Bundesland, for the public holidays (BW, BY, … NW, … TH).
        #[arg(long)]
        land: String,
        /// Exchanges per working day.
        #[arg(long)]
        capacity: u32,
        /// The Stichtag (default: today in Berlin).
        #[arg(long)]
        on: Option<Date>,
    },
    /// One lot as a countdown; with `--losakte` its members as CSV for the Prüfstelle.
    Lot {
        /// The lot's id, as `lots` lists it.
        id: String,
        /// The Bundesland, for the public holidays.
        #[arg(long)]
        land: String,
        /// Exchanges per working day.
        #[arg(long)]
        capacity: u32,
        /// The Stichtag (default: today in Berlin).
        #[arg(long)]
        on: Option<Date>,
        /// Assess it in this category (4.1, 4.2, 4.3) instead of the assumed one.
        #[arg(long)]
        category: Option<String>,
        /// Write the Losakte to this file.
        #[arg(long)]
        losakte: Option<std::path::PathBuf>,
    },
    /// A committed plan's Aufträge (work-request@1): list, show, export, receive an outcome.
    Work {
        #[command(subcommand)]
        action: WorkAction,
    },
    /// Derive every Frist again: a dry run reports, `--apply` writes.
    Rederive {
        #[arg(long)]
        apply: bool,
    },
    /// Score a model on an eval set: `NAMEPLATE_MODEL`, else the sets' reference
    /// answers. Exit 1 below the gate.
    Eval {
        /// `questions`, `bauarten`, `dialects`, `nameplates`, several with commas, or `all`.
        set: String,
        /// The eval folder.
        #[arg(long, default_value = "evals")]
        dir: std::path::PathBuf,
        /// Answer each case with the next case's reference: the run must fail its gate.
        #[arg(long)]
        perturbed: bool,
        /// Also write the run as JSON to this file: model, day, machine, each set's score.
        /// Nothing is written when a set cannot run.
        #[arg(long, value_name = "FILE")]
        report: Option<std::path::PathBuf>,
    },
    /// Ask the model (`NAMEPLATE_MODEL`) for a proposal. Records nothing.
    Propose {
        #[command(subcommand)]
        what: ProposeWhat,
    },
    /// Ask the running daemon's operations listener whether it is ready (exit 0 or 1): the
    /// image's health check, as it has no shell and no HTTP client.
    Healthcheck,
    /// Serve the desk and its API on a loopback address.
    Serve {
        /// The built desk (`npm run build` in desk/); without it, only the API.
        #[arg(long, default_value = "desk/dist", env = "NAMEPLATE_DESK_DIR")]
        desk: std::path::PathBuf,
        /// The public address (default `NAMEPLATE_HTTP_BIND`, else 127.0.0.1:8080); the
        /// probes answer on its port plus 100 (`NAMEPLATE_OPS_BIND`).
        #[arg(long)]
        bind: Option<SocketAddr>,
        /// A fixed today, for demos and screenshots.
        #[arg(long)]
        today: Option<Date>,
    },
}

#[derive(Subcommand)]
enum ProposeWhat {
    /// A question in German as a query: `propose query 'Gaszähler, die 2027 ablaufen'`.
    Query {
        /// The question, at most 500 characters.
        question: String,
    },
    /// A profile for an export the current profile reads badly, judged over the whole file.
    Profile {
        /// The export: a CSV file.
        file: std::path::PathBuf,
        /// The profile it is read with now.
        #[arg(long, default_value = "standard")]
        profile: String,
    },
}

#[derive(Subcommand)]
enum WorkAction {
    /// A plan's requests (`work show P-3`), or one request with its lines and outcomes
    /// (`work show nameplate:plan/P-3/0042`).
    Show {
        /// A plan's id or number, or a request's client_reference.
        what: String,
        /// Only these states, comma-separated (ready,sent,completed …).
        #[arg(long)]
        state: Option<String>,
    },
    /// A plan's requests as JSON Lines, one work-request@1 Request per line, to stdout.
    Export {
        /// The plan's id or number (P-3).
        plan: String,
    },
    /// Apply one outcome (a work-request@1 CloudEvent, JSON) from stdin, as a signed
    /// delivery would. For tests and for outcomes that came by another way.
    Receive,
}

#[derive(Subcommand)]
enum PlanAction {
    /// The schedule of a plan: `plan new --title T --reason turnuswechsel --scope 'sparte:gas
    /// frist:2027' --start 2027-01 --capacity 400`; with `--save` kept as a draft.
    New {
        /// What the plan is for, 1–120 characters
        #[arg(long)]
        title: String,
        /// turnuswechsel, imsys, fernauslesung or wartung.
        #[arg(long, default_value = "turnuswechsel")]
        reason: String,
        /// Which devices: a query (see Abfragen); the plan visits those installed.
        #[arg(long)]
        scope: String,
        /// The first month (YYYY-MM).
        #[arg(long)]
        start: String,
        /// Visits per month.
        #[arg(long)]
        capacity: u32,
        /// A second capacity to compare.
        #[arg(long)]
        compare: Option<u32>,
        /// One visit per place instead of per building.
        #[arg(long)]
        separate: bool,
        /// Every deadline at most this day.
        #[arg(long)]
        target: Option<Date>,
        /// iMSys: the day the notices go out (MsbG § 37 Abs. 2).
        #[arg(long)]
        notice: Option<Date>,
        /// Keep it as a draft.
        #[arg(long)]
        save: bool,
    },
    /// A plan by id or number (P-3).
    Show {
        /// The plan's id or number (P-3)
        id: String,
    },
    /// Commit a draft: its schedule today, frozen.
    Commit {
        /// The draft's id
        id: String,
        /// Your sign (1–16 characters).
        #[arg(long)]
        by: String,
    },
    /// Withdraw a committed plan.
    Withdraw {
        /// The plan's id or number (P-3)
        id: String,
        /// Your sign (1–16 characters).
        #[arg(long)]
        by: String,
        /// Why (1–500 characters).
        #[arg(long)]
        why: String,
    },
}

async fn work(store: &Store, action: WorkAction, json: bool) -> ExitCode {
    let api = Api::new(store.clone());
    match action {
        WorkAction::Show { what, .. } if what.starts_with(nameplate_core::work::REFERENCE_PREFIX) => {
            match api::work::read_request(&api, &what).await {
                Ok(r) if json => println!("{}", serde_json::to_string(&r).unwrap_or_default()),
                Ok(r) => {
                    let s = &r.summary;
                    println!(
                        "{}  {}  {} von {} Zeilen erledigt",
                        s.reference, s.state_label, s.lines_done, s.lines_total
                    );
                    if let Some(w) = &s.work_order {
                        println!("Arbeitsauftrag {w}");
                    }
                    for l in &r.lines {
                        println!(
                            "  {:>2}  {:<16} {:<12} {}",
                            l.line,
                            l.number.as_deref().unwrap_or("–"),
                            l.state.as_deref().unwrap_or("–"),
                            l.done_on.as_deref().unwrap_or("")
                        );
                        for n in &l.notes {
                            let settled =
                                l.settled_by.as_ref().map_or(String::new(), |b| format!(" (erledigt: {b})"));
                            println!("        {}: {}{settled}", n.code, n.text);
                        }
                    }
                }
                Err(p) => return problem_exit(&p, "", json),
            }
        }
        WorkAction::Show { what, state } => {
            let q = api::work::WorkQuery { state, after: None };
            match api::work::read_work(&api, &what, &q).await {
                Ok(w) if json => println!("{}", serde_json::to_string(&w).unwrap_or_default()),
                Ok(w) => {
                    let by: Vec<String> = w.counts.iter().map(|(s, n)| format!("{n} {s}")).collect();
                    println!(
                        "{} · {} Zeilen mit offenen Hinweisen · {} ohne Auftrag",
                        by.join(", "),
                        w.open_notes,
                        w.left_out
                    );
                    for r in &w.requests {
                        println!(
                            "{:<30} {:<14} {} – {}  {:>2}/{:<2} {}",
                            r.reference,
                            r.state_label,
                            r.earliest.as_deref().unwrap_or(""),
                            r.due.as_deref().unwrap_or(""),
                            r.lines_done,
                            r.lines_total,
                            if r.open_notes > 0 { "Hinweise offen" } else { "" }
                        );
                    }
                    if w.next.is_some() {
                        println!("… weitere: --json und after");
                    }
                }
                Err(p) => return problem_exit(&p, "", json),
            }
        }
        WorkAction::Export { plan } => return work_export(store, &plan).await,
        WorkAction::Receive => return work_receive(store, json).await,
    }
    ExitCode::SUCCESS
}

/// `work export`: a plan's requests as JSON Lines.
async fn work_export(store: &Store, plan: &str) -> ExitCode {
    let Some(r) = nameplated::plans::PlanRef::parse(plan) else {
        eprintln!("Diesen Plan gibt es nicht.");
        return ExitCode::from(1);
    };
    let found = match store.plan(r).await {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(3);
        }
    };
    let Some(p) = found else {
        eprintln!("Diesen Plan gibt es nicht.");
        return ExitCode::from(1);
    };
    match store.work_documents(p.id).await {
        Ok(docs) => {
            use std::io::Write as _;
            let mut out = std::io::stdout().lock();
            for d in &docs {
                if writeln!(out, "{d}").is_err() {
                    return ExitCode::from(3);
                }
            }
            eprintln!("{} Aufträge.", docs.len());
        }
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(3);
        }
    }
    ExitCode::SUCCESS
}

/// `work receive`: one outcome from stdin.
async fn work_receive(store: &Store, json: bool) -> ExitCode {
    use std::io::Read as _;
    let mut body = Vec::new();
    let limit = u64::try_from(nameplated::work_hook::MAX_BODY).unwrap_or(u64::MAX) + 1;
    if std::io::stdin().take(limit).read_to_end(&mut body).is_err()
        || body.len() > nameplated::work_hook::MAX_BODY
    {
        eprintln!("Höchstens 1 MiB von stdin.");
        return ExitCode::from(2);
    }
    match nameplated::work_hook::receive(store, &body).await {
        Ok(r) if json => println!(
            "{}",
            json!({"duplicate": r.duplicate, "state": r.state.map(nameplate_core::work::State::as_str), "recorded": r.recorded,
                   "notes": r.notes, "unknown_lines": r.unknown_lines})
        ),
        Ok(r) if r.duplicate => println!("Schon empfangen: nichts geändert."),
        Ok(r) => {
            println!(
                "{}: {} Fakten erfasst, {} Hinweise.",
                r.state.map_or("–", |s| s.label()),
                r.recorded,
                r.notes.len()
            );
            for (line, code) in &r.notes {
                println!("  Zeile {line}: {code}");
            }
            if !r.unknown_lines.is_empty() {
                println!("  Zeilen ohne Auftrag: {}", r.unknown_lines.join(", "));
            }
        }
        Err(p) => return problem_exit(&p, "", json),
    }
    ExitCode::SUCCESS
}

fn figures_text(f: &api::plans::FiguresAnswer) -> String {
    let risk = f.largest_risk_days.map_or_else(String::new, |d| format!(", bis {d} Tage"));
    format!(
        "{:<28} {:>7} Geräte {:>7} Besuche {:>4} Monate {:>6} nach Frist{risk}",
        f.label,
        zahl(f.members.into()),
        zahl(f.visits.into()),
        f.months_used,
        zahl(f.late.into())
    )
}

fn schedule_text(s: &api::plans::ScheduleAnswer) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let earliest = nameplate_core::plan::Month::parse(&s.earliest)
        .map_or_else(|| s.earliest.clone(), nameplate_core::plan::Month::label);
    let _ = writeln!(out, "Frühester Monat: {earliest}");
    if let Some(r) = &s.rule {
        let _ = writeln!(out, "  {}: {}", r.reference, r.wording);
    }
    for m in &s.months {
        let late =
            if m.late > 0 { format!("  ▲ {} nach Frist", zahl(m.late.into())) } else { String::new() };
        let _ = writeln!(
            out,
            "{:<16} {:>6} Besuche {:>7} Geräte{late}",
            m.label,
            zahl(m.visits.into()),
            zahl(m.devices.into())
        );
    }
    let _ = writeln!(out, "\nSzenarien");
    for f in &s.scenarios {
        let _ = writeln!(out, "  {}", figures_text(f));
    }
    if !s.late_members.is_empty() {
        let _ = writeln!(out, "\nNach Frist");
        for l in &s.late_members {
            let _ = writeln!(
                out,
                "  {:<12} Frist {}  Besuch {}",
                l.number,
                day(Some(&l.deadline)),
                l.month.as_deref().unwrap_or("in keinem Monat")
            );
        }
    }
    out
}

fn plan_text(p: &api::plans::PlanAnswer) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let name = p.number.clone().unwrap_or_else(|| "Entwurf".to_owned());
    let _ = writeln!(out, "{name} · {} · {} ({})", p.settings.title, p.settings.reason_label, p.state);
    let _ = writeln!(
        out,
        "  {} · ab {} · {} Besuche im Monat",
        p.settings.scope, p.settings.start, p.settings.capacity
    );
    if let (Some(at), Some(by)) = (&p.committed_at, &p.committed_by) {
        let _ = writeln!(out, "  festgeschrieben {at} von {by}");
    }
    if let (Some(at), Some(by), Some(why)) = (&p.withdrawn_at, &p.withdrawn_by, &p.withdrawn_why) {
        let _ = writeln!(out, "  zurückgezogen {at} von {by}: {why}");
    }
    if let Some(s) = &p.schedule {
        out.push_str(&schedule_text(s));
    }
    if let Some(pr) = &p.problem {
        let _ = writeln!(out, "  Kein Zeitplan ({}): {}", pr.code, pr.detail);
    }
    if let Some(pr) = &p.progress {
        let _ = writeln!(
            out,
            "  {} von {} Besuchen erledigt, {} von {} Geräten",
            pr.done, pr.visits, pr.done_members, pr.members
        );
        for w in &pr.waves {
            let _ = writeln!(
                out,
                "  {:<16} {:>6} / {:>6} erledigt",
                w.label,
                zahl(w.done.into()),
                zahl(w.visits.into())
            );
        }
    }
    out
}

/// Refusals of the file or the profile as a whole: exit 2.
const FILE_REFUSALS: [&str; 9] = [
    "profile-unknown",
    "profile-invalid",
    "file-too-large",
    "encoding-invalid",
    "header-missing",
    "column-missing",
    "column-ambiguous",
    "rows-too-many",
    "handle-invalid",
];

trait MaxCode {
    fn max_code(self, code: u8) -> ExitCode;
}

impl MaxCode for ExitCode {
    /// A refusal's exit code raised to `code` (a refused file is a usage error).
    fn max_code(self, code: u8) -> ExitCode {
        if self == ExitCode::SUCCESS { self } else { ExitCode::from(code) }
    }
}

/// The import report as German text: counts, then what to look at.
#[allow(clippy::too_many_lines)]
fn report_text(r: &import::Report) -> String {
    use std::fmt::Write as _;
    let mut s = String::new();
    let c = &r.counts;
    let n = |x: usize| zahl(x as u64);
    let _ = writeln!(s, "Abgleich mit Profil {} ({}): {} Zeilen", r.profile.name, r.profile.title, n(c.rows));
    let _ = writeln!(
        s,
        "  {} neu · {} geändert · {} umgezogen · {} ausgebaut · {} unverändert · {} abgewiesen",
        n(c.new),
        n(c.changed),
        n(c.moved),
        n(c.removed),
        n(c.unchanged),
        n(c.refused)
    );
    if c.absent > 0 {
        let _ = writeln!(
            s,
            "  {} Geräte im Register stehen nicht in der Datei; sie bleiben, wie sie sind.",
            zahl(c.absent)
        );
    }
    for b in &r.bauarten {
        let what = if b.class == "new" { "neue Bauart" } else { "Bauart weicht ab" };
        let _ = writeln!(
            s,
            "  {what}: {} {} · Anlage 7 {}{}",
            b.flag,
            b.designation,
            b.row.as_deref().unwrap_or("–"),
            b.register_row.as_ref().map(|x| format!(" (Register: {x}, bleibt)")).unwrap_or_default()
        );
    }
    if !r.refusals.is_empty() {
        let _ = writeln!(s, "\nAbgewiesen, nach Grund:");
        for g in r.refusals.iter().take(20) {
            let lines: Vec<String> = g.lines.iter().map(u32::to_string).collect();
            let more = if g.count > g.lines.len() { " …" } else { "" };
            // The value once: in the message when it names it, else after the column.
            let at = match (g.column.is_empty(), g.value.is_empty() || g.message.contains(&g.value)) {
                (true, _) => String::new(),
                (false, true) => format!(" in {}", g.column),
                (false, false) => format!(" in {} „{}“", g.column, g.value),
            };
            let _ = writeln!(
                s,
                "  {}× {}{at}: {} (Zeile {}{more})",
                n(g.count),
                g.code,
                g.message,
                lines.join(", ")
            );
        }
        if r.refusals.len() > 20 {
            let _ = writeln!(s, "  … und {} weitere Gründe (--json zeigt alle)", r.refusals.len() - 20);
        }
    }
    if !r.changes.is_empty() {
        let _ = writeln!(s, "\nÄnderungen:");
        for ch in r.changes.iter().take(20) {
            let fields: Vec<String> = ch
                .fields
                .iter()
                .map(|f| {
                    format!(
                        "{} {} → {}",
                        f.field,
                        f.before.as_deref().unwrap_or("–"),
                        f.after.as_deref().unwrap_or("–")
                    )
                })
                .collect();
            let _ = writeln!(s, "  Zeile {} · {} · {}", ch.line, ch.number, fields.join(" · "));
        }
        let shown = c.changed + c.moved + c.removed;
        if shown > 20 {
            let _ = writeln!(s, "  … und {} weitere (--json zeigt bis zu {})", n(shown - 20), import::LISTED);
        }
    }
    let f = &r.fristen;
    if f.compared > 0 {
        let _ = writeln!(
            s,
            "\nEichfrist laut ERP: {} von {} weichen ab (verglichen, nicht übernommen).",
            n(f.differing),
            n(f.compared)
        );
        for x in f.rows.iter().take(10) {
            let _ = writeln!(
                s,
                "  Zeile {} · {} · ERP {} · nameplate {}",
                x.line,
                x.number,
                erp_day(&x.erp),
                x.nameplate
                    .as_deref()
                    .and_then(|d| d.parse().ok())
                    .map_or_else(|| "–".to_owned(), |d| de(Some(d)))
            );
        }
    }
    if let Some(p) = &r.previously {
        let _ = writeln!(s, "\nDiese Datei wurde schon übernommen: am {} von {}.", when(&p.at), p.by);
    }
    match &r.import {
        Some(i) => {
            let _ = writeln!(s, "\nÜbernommen als import:{} · {} Fakten · von {}.", i.id, n(i.facts), i.by);
        }
        None => {
            let _ = writeln!(
                s,
                "\nVorschau: nichts wurde geschrieben ({} Fakten bei Übernahme). Übernehmen mit --commit --by <kürzel>.",
                n(c.facts)
            );
        }
    }
    s
}

/// The ERP's Frist as a German reader writes it: a day „31.12.2027“ or a year „2028“.
fn erp_day(erp: &str) -> String {
    erp.parse::<Date>().map_or_else(|_| erp.to_owned(), |d| de(Some(d)))
}

/// An instant in Berlin: „07.12.2026, 09:14“.
fn when(at: &str) -> String {
    at.parse::<Timestamp>().map_or_else(
        |_| at.to_owned(),
        |t| {
            let z = t.to_zoned_datetime(
                jiff::tz::TimeZone::get("Europe/Berlin").unwrap_or(jiff::tz::TimeZone::UTC),
            );
            format!("{}, {}", de(Some(z.date())), z.strftime("%H:%M"))
        },
    )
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

fn day(iso: Option<&str>) -> String {
    de(iso.and_then(|d| d.parse().ok()))
}

fn list_text(l: &api::DeviceList) -> String {
    use std::fmt::Write as _;
    let mut s = String::new();
    let what = if l.query.is_empty() {
        "alle Geräte im Bestand".to_owned()
    } else {
        l.terms.iter().map(|t| t.label.as_str()).collect::<Vec<_>>().join(" · ")
    };
    let total = l.total.map_or_else(String::new, |t| format!("{} Geräte · ", zahl(t)));
    let _ = writeln!(s, "{total}{what} · Stichtag {}", day(Some(&l.as_of.on)));
    for i in &l.items {
        let status = match i.status {
            api::DeviceStatus::Valid => "gültig",
            api::DeviceStatus::Expiring => "läuft ab",
            api::DeviceStatus::Expired => "abgelaufen",
            api::DeviceStatus::EndedEarly => "vorzeitig beendet",
            api::DeviceStatus::NoFrist => "ohne Frist",
        };
        let findings: Vec<&str> = i
            .findings
            .iter()
            .filter_map(|c| {
                nameplate_core::finding::Check::from_code(c).map(nameplate_core::finding::Check::word)
            })
            .collect();
        let findings =
            if findings.is_empty() { String::new() } else { format!("  [{}]", findings.join(", ")) };
        let _ = writeln!(
            s,
            "{:<10}  {:<12} {} {:<20} {:<17} {}{findings}",
            if i.due.is_some() { day(i.due.as_deref()) } else { "—".to_owned() },
            i.number,
            i.flag,
            i.bauart,
            status,
            i.place.as_deref().unwrap_or("im Lager"),
        );
    }
    if let Some(n) = &l.next_cursor {
        let _ = writeln!(s, "… weiter mit --cursor {n}");
    }
    s
}

fn findings_text(f: &api::Findings) -> String {
    use std::fmt::Write as _;
    let mut s = String::new();
    let _ = writeln!(s, "Befunde am {}: {}", day(Some(&f.as_of.on)), zahl(f.total));
    for c in &f.checks {
        let check = nameplate_core::finding::Check::from_code(&c.code);
        let mark = if c.subjects == 0 { "○" } else { check.map_or("•", |c| c.severity().mark()) };
        let since = c.since.as_deref().map_or_else(String::new, |d| format!(" · seit {}", day(Some(d))));
        let _ = writeln!(s, "\n{mark} {:>7}  {}{since}", zahl(c.subjects), c.title);
        if c.subjects == 0 {
            continue;
        }
        let _ = writeln!(s, "           {} · {}", c.rule.reference, c.query);
        let _ = writeln!(s, "           → {}", c.action);
        for o in &c.oldest {
            let _ = writeln!(s, "             {} — {}", o.label, o.detail);
        }
    }
    s
}

fn lot_line(s: &mut String, l: &api::lots::LotLine) {
    use std::fmt::Write as _;
    let _ = writeln!(
        s,
        "{} {} · Fristende {} · {} Geräte · Kategorie {} · {}",
        l.flag,
        l.designation,
        day(Some(&l.last_day)),
        zahl(u64::from(l.size)),
        l.category,
        l.verdict_text
    );
    if let Some(safe) = &l.safe_start {
        let left = match l.days_left {
            Some(-1) => "seit gestern vorbei".to_owned(),
            Some(n) if n < 0 => format!("seit {} Tagen vorbei", -n),
            Some(0) => "heute".to_owned(),
            Some(1) => "morgen".to_owned(),
            Some(n) => format!("in {n} Tagen"),
            None => String::new(),
        };
        let _ = writeln!(s, "   Spätester sicherer Prüfbeginn: {} ({left})", day(Some(safe)));
    }
    if let Some(b) = &l.best {
        let _ = writeln!(
            s,
            "   Bester Prüfbeginn: {}–{} → verlängert bis {}",
            day(Some(&b.from)),
            day(Some(&b.to)),
            day(Some(&b.extended_to))
        );
    }
}

fn lots_text(l: &api::lots::LotList) -> String {
    use std::fmt::Write as _;
    let mut s = String::new();
    let _ = writeln!(
        s,
        "Lose am {} · {} · {} Wechsel pro Arbeitstag\n{}",
        day(Some(&l.as_of.on)),
        l.land,
        zahl(u64::from(l.capacity)),
        l.decision
    );
    if l.lots.is_empty() {
        let _ = writeln!(s, "\nKein Los.");
    }
    for x in &l.lots {
        s.push('\n');
        lot_line(&mut s, x);
        let _ = writeln!(s, "   {}", x.query);
    }
    if l.without > 0 {
        let _ = writeln!(
            s,
            "\nOhne Los: {} Geräte (keine Stichprobe für ihre Zeile der Anlage 7).",
            zahl(l.without)
        );
    }
    s
}

fn lot_text(a: &api::lots::LotAnswer) -> String {
    use std::fmt::Write as _;
    let mut s = String::new();
    lot_line(&mut s, &a.lot);
    if let Some(why) = &a.lot.category_assumed {
        let _ = writeln!(s, "   Kategorie {}: {why}", a.lot.category);
    }
    if let Some(n) = a.lot.sample {
        let _ = writeln!(s, "   Stichprobe: {n} Geräte");
    }
    let _ = writeln!(s, "\nHomogenität");
    for c in &a.homogeneity.checked {
        let _ = writeln!(s, "   {} {}: {}", if c.ok { "✓" } else { "✗" }, c.label, c.detail);
    }
    let _ = writeln!(s, "   ? prüfe selbst: {}", a.homogeneity.unchecked.join(", "));
    let (stock, early) = (a.homogeneity.in_stock, a.homogeneity.ended_early);
    if stock + early > 0 {
        let _ = writeln!(s, "   nicht im Los: {} im Lager, {} vorzeitig beendet", zahl(stock), zahl(early));
    }
    if !a.prior_lots.is_empty() {
        let _ = writeln!(s, "   frühere Lose: {}", a.prior_lots.join(", "));
    }
    let _ = writeln!(s, "\n{}\n{}", a.lot.query, a.decision);
    s
}

/// A refused request: the problem, and under a refused query a caret at its position.
fn problem_exit(p: &nameplate_service::Problem, query: &str, json: bool) -> ExitCode {
    if json {
        println!("{}", serde_json::to_string(p).unwrap_or_default());
    } else {
        eprintln!("Abgelehnt ({}): {}", p.code, p.detail);
        if let Some(n) = p.position {
            eprintln!("  {query}");
            eprintln!("  {}^", " ".repeat(n.saturating_sub(1) as usize));
        }
    }
    if p.status >= 500 { ExitCode::from(3) } else { ExitCode::from(2) }
}

fn today() -> Date {
    Timestamp::now()
        .to_zoned_datetime(jiff::tz::TimeZone::get("Europe/Berlin").unwrap_or(jiff::tz::TimeZone::UTC))
        .date()
}

/// `nameplated eval`: every named set scored, exit 1 when one is below its gate.
/// The machine an eval ran on: what a reader needs to weigh its speed and its numbers.
fn machine() -> serde_json::Value {
    let cpu = if cfg!(target_os = "macos") {
        std::process::Command::new("sysctl")
            .args(["-n", "machdep.cpu.brand_string"])
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
    } else {
        std::fs::read_to_string("/proc/cpuinfo").ok().and_then(|c| {
            c.lines()
                .find(|l| l.starts_with("model name"))
                .and_then(|l| l.split_once(':'))
                .map(|(_, v)| v.to_owned())
        })
    };
    let memory = if cfg!(target_os = "macos") {
        std::process::Command::new("sysctl")
            .args(["-n", "hw.memsize"])
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .and_then(|s| s.trim().parse::<u64>().ok())
            .map(|b| b >> 30)
    } else {
        None
    };
    json!({"os": std::env::consts::OS, "arch": std::env::consts::ARCH,
           "cpu": cpu.map(|c| c.trim().to_owned()), "memory_gib": memory})
}

async fn eval(
    set: &str,
    dir: &std::path::Path,
    perturbed: bool,
    json: bool,
    report: Option<&std::path::Path>,
) -> ExitCode {
    use nameplated::evals::{self, Set};
    let sets: Vec<Set> = if set == "all" {
        Set::ALL.to_vec()
    } else {
        let mut sets = Vec::new();
        for name in set.split(',').map(str::trim) {
            let Some(s) = Set::parse(name) else {
                eprintln!("Kein Eval-Satz „{name}“: questions, bauarten, dialects, nameplates oder all.");
                return ExitCode::from(2);
            };
            sets.push(s);
        }
        sets
    };
    let configured = if perturbed { Ok(None) } else { nameplated::model::Model::from_env() };
    let model = match configured.and_then(|m| m.map_or_else(|| evals::reference(dir, &sets, perturbed), Ok)) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let mut passed = true;
    let mut out = Vec::new();
    for s in sets {
        let started = std::time::Instant::now();
        match evals::run(&model, dir, s, today()).await {
            Ok(score) => {
                passed &= score.passed();
                if !json {
                    println!("{}", score.report());
                }
                out.push(json!({"set": s.name(), "model": model.name(), "percent": (score.percent() * 10.0).round() / 10.0,
                    "gate": s.gate(), "passed": score.passed(), "right": score.right, "total": score.total,
                    "seconds": started.elapsed().as_secs(),
                    "fields": score.fields.iter().map(|(f, r, t)| json!({"field": f, "right": r, "total": t})).collect::<Vec<_>>(),
                    "misses": score.misses}));
            }
            Err(e) => {
                eprintln!("{e}");
                return ExitCode::from(2);
            }
        }
    }
    if let Some(path) = report {
        let doc = json!({"model": model.name(), "effort": config::setting("model-effort").ok().flatten(),
            "date": today().to_string(), "nameplate": env!("CARGO_PKG_VERSION"), "machine": machine(),
            "sets": out.iter().map(|s| { let mut s = s.clone(); s.as_object_mut().map(|o| o.remove("model")); s }).collect::<Vec<_>>()});
        let text = serde_json::to_string_pretty(&doc).unwrap_or_default() + "\n";
        if let Err(e) = std::fs::write(path, text) {
            eprintln!("{}: {e}", path.display());
            return ExitCode::from(2);
        }
    }
    if json {
        println!("{}", serde_json::Value::Array(out));
    } else {
        println!("Modell: {}", model.name());
    }
    if passed { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

/// `nameplated propose`: the model's proposal and the judge's word, recorded nowhere.
async fn propose(what: &ProposeWhat, json: bool) -> ExitCode {
    use nameplated::proposals::{self as ask, Refused};
    let model = match nameplated::model::Model::from_env() {
        Ok(Some(m)) => m,
        Ok(None) => {
            eprintln!("Kein Modell eingerichtet ({}). nameplate arbeitet ohne.", config::env_var("model"));
            return ExitCode::from(2);
        }
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let refused = |e: Refused| {
        let text = match e {
            Refused::Model(f) => f.problem().2.to_owned(),
            Refused::Unanswered(q) => format!("Keine lesbare Abfrage: {q}"),
            Refused::Input(r) => r.message,
        };
        eprintln!("{text}");
        ExitCode::from(1)
    };
    match what {
        ProposeWhat::Query { question } => {
            let q = match nameplate_core::proposal::question(question) {
                Ok(q) => q,
                Err(r) => {
                    eprintln!("{}", r.message);
                    return ExitCode::from(2);
                }
            };
            match ask::query(&model, q, today()).await {
                Ok((text, _)) if json => {
                    println!(
                        "{}",
                        json!({"question": q, "query": text, "model": model.name(), "disclosure": nameplate_core::proposal::DISCLOSURE})
                    );
                }
                Ok((text, _)) => {
                    println!("{text}");
                    eprintln!("{} ({})", nameplate_core::proposal::DISCLOSURE, model.name());
                }
                Err(e) => return refused(e),
            }
        }
        ProposeWhat::Profile { file, profile } => {
            let profiles = match Profiles::load(
                std::env::var_os("NAMEPLATE_PROFILE_DIR").as_deref().map(std::path::Path::new),
            ) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::from(2);
                }
            };
            let current = match profiles.resolve(profile) {
                Ok(p) => p,
                Err(r) => {
                    eprintln!("{}", r.message);
                    return ExitCode::from(2);
                }
            };
            let bytes = match std::fs::read(file) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("{}: {e}", file.display());
                    return ExitCode::from(2);
                }
            };
            match ask::profile(&model, &current, &bytes).await {
                Ok(p) => return print_profile(&p, &model.name(), json),
                Err(e) => return refused(e),
            }
        }
    }
    ExitCode::SUCCESS
}

/// A proposed profile: the TOML on stdout, the verdict on stderr; exit 1 when it reads worse.
fn print_profile(p: &nameplated::proposals::ProfileProposal, model: &str, json: bool) -> ExitCode {
    use nameplate_core::proposal::{DISCLOSURE, ProfileVerdict};
    let j = &p.judgement;
    if json {
        println!(
            "{}",
            json!({"toml": p.toml, "verdict": j.verdict, "rows": j.rows,
            "refused_before": j.refused_before, "refused_after": j.refused_after,
            "worse_count": j.worse_count, "worse": j.worse, "model": model,
            "disclosure": DISCLOSURE})
        );
    } else {
        print!("{}", p.toml);
        let word = match j.verdict {
            ProfileVerdict::Better => "Liest besser",
            ProfileVerdict::Same => "Liest gleich",
            ProfileVerdict::Worse => "Liest schlechter",
            ProfileVerdict::Invalid => "Kein gültiges Profil",
        };
        eprintln!(
            "{word}. Abgelehnt: {} → {} von {} Zeilen; anders gelesen: {}.",
            zahl(j.refused_before as u64),
            zahl(j.refused_after as u64),
            zahl(j.rows as u64),
            zahl(j.worse_count as u64)
        );
        for w in &j.worse {
            eprintln!("  Zeile {}: {}", w.line, w.what);
        }
        eprintln!("{DISCLOSURE} ({model})");
    }
    if matches!(j.verdict, ProfileVerdict::Worse | ProfileVerdict::Invalid) {
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

fn fail(e: &Error, json: bool) -> ExitCode {
    match e {
        Error::Refused(r) => {
            if json {
                println!("{}", json!({"refused": r.code, "field": r.field, "message": r.message}));
            } else {
                eprintln!("Abgelehnt ({}): {}", r.code, r.message);
            }
            ExitCode::from(1)
        }
        Error::Db(e) => {
            eprintln!("Das Register ist nicht erreichbar: {e}");
            ExitCode::from(3)
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli).await {
        Ok(code) => code,
        Err((e, json)) => fail(&e, json),
    }
}

#[allow(clippy::too_many_lines)]
async fn run(cli: Cli) -> Result<ExitCode, (Error, bool)> {
    let json = cli.json;
    let err = |e: Error| (e, json);
    let me = nameplate_service::identity!();
    let setting = |key: &str| match config::secret(key) {
        Ok(Some(v)) => Ok(v),
        Ok(None) => {
            eprintln!("{} fehlt (oder {}).", config::env_var(key), config::file_var(key));
            Err(ExitCode::from(2))
        }
        Err(e) => {
            eprintln!("{e}");
            Err(ExitCode::from(2))
        }
    };
    if let Command::Schema = &cli.command {
        let owner = match setting("owner-url") {
            Ok(v) => v,
            Err(code) => return Ok(code),
        };
        if Store::apply_schema(&owner).await.map_err(err)? {
            println!("Schema angelegt.");
        } else {
            println!("Schema steht schon.");
        }
        return Ok(ExitCode::SUCCESS);
    }
    match &cli.command {
        Command::Eval { set, dir, perturbed, report } => {
            return Ok(eval(set, dir, *perturbed, json, report.as_deref()).await);
        }
        Command::Healthcheck => {
            let ops = serve::public_address("127.0.0.1:8080").and_then(serve::ops_address);
            let said = match ops {
                Ok(addr) => nameplate_service::health::probe(addr).await,
                Err(e) => Err(e.to_string()),
            };
            return Ok(match said {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::from(1)
                }
            });
        }
        Command::Propose { what } => return Ok(propose(what, json).await),
        _ => {}
    }
    // SR-011: without sign-in the desk is for this machine only; refused before anything
    // connects, as is a half-set sign-in or hook.
    let (public, sign_in, hooks, dev) = match &cli.command {
        Command::Serve { bind, .. } => {
            let sign_in = match nameplate_service::auth::SignIn::from_env() {
                // The MCP server only reads.
                Ok(s) => s.map(|s| s.read_only(nameplated::mcp::PATH)),
                Err(e) => {
                    eprintln!("{e}");
                    return Ok(ExitCode::from(2));
                }
            };
            // SR-006: only the development switch opens the desk without sign-in.
            let dev = match serve::dev_public() {
                Ok(true) if sign_in.is_some() => Err(serve::ServerError::DevPublicWithSignIn),
                other => other,
            };
            let dev = match dev {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("{e}");
                    return Ok(ExitCode::from(2));
                }
            };
            if dev {
                eprintln!(
                    "⚠ {}=true: ohne Anmeldung auf jeder Adresse – nur zum Entwickeln.",
                    config::env_var(serve::DEV_PUBLIC)
                );
            }
            let public = bind
                .map_or_else(|| serve::public_address("127.0.0.1:8080"), Ok)
                .and_then(|a| if sign_in.is_some() || dev { Ok(a) } else { serve::loopback_only(a) });
            let hooks = serve::hooks_address().map_err(|e| e.to_string()).and_then(|bind| {
                let hooks = nameplated::hooks::Hooks::from_env(bind.is_some()).map_err(|e| e.to_string())?;
                Ok(bind.zip(hooks))
            });
            match (public, hooks) {
                (Ok(a), Ok(h)) => (Some(a), sign_in, h, dev),
                (Err(e), _) => {
                    eprintln!("{e}");
                    return Ok(ExitCode::from(2));
                }
                (_, Err(e)) => {
                    eprintln!("{e}");
                    return Ok(ExitCode::from(2));
                }
            }
        }
        _ => (None, None, None, false),
    };
    if let Command::Seed { scale, seed, on, sites: Some(path), .. } = &cli.command {
        let on = on.unwrap_or_else(today);
        let sites = musterstadt::generate(Plan { scale: *scale, seed: *seed, on }).sites();
        if let Err(e) = std::fs::write(path, &sites) {
            eprintln!("{}: {e}", path.display());
            return Ok(ExitCode::from(2));
        }
        let n = sites.split(|b| *b == b'\n').filter(|l| !l.is_empty()).count().saturating_sub(1);
        eprintln!("{n} Standorte für fieldlink in {}.", path.display());
    }
    if let Command::Seed { scale, seed, on, export: Some(path), .. } = &cli.command {
        let on = on.unwrap_or_else(today);
        let estate = musterstadt::generate(Plan { scale: *scale, seed: *seed, on });
        let bytes = estate.export(on);
        if let Err(e) = std::fs::write(path, &bytes) {
            eprintln!("{}: {e}", path.display());
            return Ok(ExitCode::from(2));
        }
        let rows = bytes.split(|b| *b == b'\n').filter(|l| !l.is_empty()).count().saturating_sub(1);
        if json {
            println!("{}", json!({"file": path, "rows": rows}));
        } else {
            println!(
                "Stadtwerke Musterstadt ×{scale} als Export: {} Zeilen in {} (Profil standard).",
                zahl(rows as u64),
                path.display()
            );
        }
        return Ok(ExitCode::SUCCESS);
    }
    // The file and the profile are read before anything connects: a wrong path or profile
    // needs no database to say so.
    let import = match &cli.command {
        Command::Import { file, profile, .. } => {
            let profiles = match Profiles::load(
                std::env::var_os("NAMEPLATE_PROFILE_DIR").as_deref().map(std::path::Path::new),
            ) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("{e}");
                    return Ok(ExitCode::from(2));
                }
            };
            let profile = match profiles.resolve(profile) {
                Ok(p) => p,
                Err(r) => return Ok(fail(&Error::Refused(r), json).max_code(2)),
            };
            match std::fs::metadata(file).map(|m| m.len()) {
                Ok(n) if n > nameplate_core::import::read::MAX_FILE as u64 => {
                    eprintln!(
                        "Eine Datei hat höchstens {} MiB.",
                        nameplate_core::import::read::MAX_FILE >> 20
                    );
                    return Ok(ExitCode::from(2));
                }
                Err(e) => {
                    eprintln!("{}: {e}", file.display());
                    return Ok(ExitCode::from(2));
                }
                Ok(_) => {}
            }
            match std::fs::read(file) {
                Ok(bytes) => Some((profile, bytes)),
                Err(e) => {
                    eprintln!("{}: {e}", file.display());
                    return Ok(ExitCode::from(2));
                }
            }
        }
        _ => None,
    };
    let url = match setting("database-url") {
        Ok(v) => v,
        Err(code) => return Ok(code),
    };
    let pool = database::connect(&url, me, 16).await.map_err(|e| (Error::Db(e), json))?;
    let store = Store::from_pool(pool);
    match cli.command {
        Command::Schema | Command::Eval { .. } | Command::Propose { .. } | Command::Healthcheck => {
            unreachable!("handled above")
        }
        Command::Seed { scale, seed, on, once, .. } => {
            let on = on.unwrap_or_else(today);
            let started = std::time::Instant::now();
            let estate = musterstadt::generate(Plan { scale, seed, on });
            let loaded = match musterstadt::load(&store, &estate).await {
                Err(Error::Refused(r)) if once && r.code == "register-not-empty" => {
                    println!("Das Register ist schon gefüllt; nichts geladen.");
                    return Ok(ExitCode::SUCCESS);
                }
                loaded => loaded.map_err(err)?,
            };
            if json {
                println!(
                    "{}",
                    json!({"devices": loaded.devices, "facts": loaded.facts, "seconds": started.elapsed().as_secs_f64()})
                );
            } else {
                println!(
                    "Stadtwerke Musterstadt ×{scale} geladen: {} Geräte, {} Fakten, Stand {} ({:.1} s).",
                    zahl(loaded.devices),
                    zahl(loaded.facts),
                    de(Some(on)),
                    started.elapsed().as_secs_f64()
                );
            }
        }
        Command::Import { commit, by, on, .. } => {
            let Some((profile, bytes)) = import else { unreachable!("read above") };
            let on = on.unwrap_or_else(today);
            let result = if commit {
                import::commit(&store, &profile, &bytes, on, None, by.as_deref().unwrap_or_default()).await
            } else {
                import::preview(&store, &profile, &bytes, on).await
            };
            let report = match result {
                Ok(r) => r,
                Err(Error::Refused(r)) if FILE_REFUSALS.contains(&r.code) => {
                    return Ok(fail(&Error::Refused(r), json).max_code(2));
                }
                Err(e) => return Err(err(e)),
            };
            if json {
                println!("{}", serde_json::to_string(&report).unwrap_or_default());
            } else {
                print!("{}", report_text(&report));
            }
            if report.import.is_none() && report.counts.refused > 0 {
                return Ok(ExitCode::from(1));
            }
        }
        Command::Record => {
            let mut input = String::new();
            if std::io::stdin()
                .take(nameplate_core::register::MAX_BATCH as u64 + 1)
                .read_to_string(&mut input)
                .is_err()
            {
                eprintln!("Die Eingabe ist kein UTF-8-Text.");
                return Ok(ExitCode::from(2));
            }
            let facts = match parse_batch(&input) {
                Ok(f) => f,
                Err((i, r)) => {
                    if json {
                        println!(
                            "{}",
                            json!({"refused": r.code, "index": i, "field": r.field, "message": r.message})
                        );
                    } else {
                        eprintln!("Fakt {i} abgelehnt ({}): {}", r.code, r.message);
                    }
                    return Ok(ExitCode::from(1));
                }
            };
            match store.record(&facts).await {
                Ok(new) => {
                    let known = facts.len() - new;
                    if json {
                        println!("{}", json!({"recorded": new, "already_recorded": known}));
                    } else if known > 0 {
                        println!(
                            "{} Fakten erfasst, {} waren schon erfasst.",
                            zahl(new as u64),
                            zahl(known as u64)
                        );
                    } else {
                        println!("{} Fakten erfasst.", zahl(new as u64));
                    }
                }
                Err((i, Error::Refused(r))) => {
                    if json {
                        println!(
                            "{}",
                            json!({"refused": r.code, "index": i, "field": r.field, "message": r.message})
                        );
                    } else {
                        eprintln!("Fakt {i} abgelehnt ({}): {} Nichts wurde erfasst.", r.code, r.message);
                    }
                    return Ok(ExitCode::from(1));
                }
                Err((_, e)) => return Err(err(e)),
            }
        }
        Command::Device { key, on, known_at } => {
            let on = on.unwrap_or_else(today);
            let Some(id) = store.find(&key).await.map_err(err)? else {
                eprintln!("Kein Gerät zu „{key}“.");
                return Ok(ExitCode::from(1));
            };
            let Some(v) = store.device(id, known_at).await.map_err(err)? else {
                eprintln!("Zu diesem Kenntnisstand ist das Gerät nicht erfasst.");
                return Ok(ExitCode::from(1));
            };
            let i = &v.device.identity;
            let place = v.device.installation_on(on);
            let e = v.frist.eichfrist.as_ref();
            if json {
                println!(
                    "{}",
                    json!({
                        "device": v.device.id, "number": i.number, "bauart": v.bauart.designation,
                        "lifecycle": v.device.lifecycle(on).map(nameplate_core::register::device::Lifecycle::as_str),
                        "place": place.map(|p| p.place.to_string()), "role": place.map(|p| p.role.as_str()),
                        "status": v.frist.status(on).as_str(), "due": v.frist.due().map(|d| d.to_string()),
                        "eichfrist": e, "derivation": v.frist.derivation, "digest": v.frist.digest,
                        "facts": v.facts.len(),
                    })
                );
            } else {
                println!(
                    "{} · {} {} · Seriennummer {}",
                    i.number, v.bauart.flag, v.bauart.designation, i.serial
                );
                println!(
                    "Am {}: {}{}",
                    de(Some(on)),
                    v.device.lifecycle(on).map_or("noch nicht erhalten", |l| l.label()),
                    place.map(|p| format!(" bei {} ({})", p.place, p.role.label())).unwrap_or_default()
                );
                println!("Eichfrist: {} · fällig {}", v.frist.status(on).label(), de(v.frist.due()));
                if let Some(d) = &v.frist.derivation {
                    for (n, s) in d.steps.iter().enumerate() {
                        println!("  {}. {} — {} [{}]", n + 1, s.result, s.text, s.citation.reference);
                    }
                }
                if let Some(g) = v.frist.gap {
                    println!("  {}", g.reason());
                }
            }
        }
        Command::Place { key, on, known_at } => {
            let on = on.unwrap_or_else(today);
            let Ok(place) = PlaceKey::parse(&key, "place") else {
                eprintln!("„{key}“ ist weder MeLo-ID noch Standort.");
                return Ok(ExitCode::from(2));
            };
            let at = store.place(&place, on, known_at).await.map_err(err)?;
            if json {
                let m: serde_json::Map<String, serde_json::Value> =
                    at.iter().map(|(r, d)| (r.as_str().to_owned(), json!(d))).collect();
                println!("{}", serde_json::Value::Object(m));
            } else if at.is_empty() {
                println!("Bei {place} ist am {} nichts eingebaut.", de(Some(on)));
            } else {
                for (r, d) in at {
                    println!("{:<12} {d}", r.label());
                }
            }
        }
        Command::Find { query, on, cursor, limit } => {
            let api = Api::new(store.clone());
            let p = api::ListParams {
                q: Some(query.clone()),
                on: Some(on.unwrap_or_else(today).to_string()),
                cursor,
                limit: Some(limit),
            };
            match api::read_devices(&api, &p).await {
                Ok(list) if json => println!("{}", serde_json::to_string(&list).unwrap_or_default()),
                Ok(list) => print!("{}", list_text(&list)),
                Err(p) => return Ok(problem_exit(&p, &query, json)),
            }
        }
        Command::Findings { on } => {
            let api = Api::new(store.clone());
            let p = api::OnParam { on: Some(on.unwrap_or_else(today).to_string()) };
            match api::read_findings(&api, &p).await {
                Ok(f) if json => println!("{}", serde_json::to_string(&f).unwrap_or_default()),
                Ok(f) => print!("{}", findings_text(&f)),
                Err(p) => return Ok(problem_exit(&p, "", json)),
            }
        }
        Command::Horizon { on, to } => {
            let on = on.unwrap_or_else(today);
            let to = to.unwrap_or(on.year() + api::YEARS_AHEAD);
            let h = store.horizon(on, to).await.map_err(err)?;
            if json {
                let years: serde_json::Map<String, serde_json::Value> =
                    (on.year()..=to).map(|y| (y.to_string(), json!(h.total(Some(y))))).collect();
                println!("{}", json!({"overdue": h.total(None), "years": years}));
            } else {
                println!("überfällig  {:>9}", zahl(h.total(None)));
                for y in on.year()..=to {
                    println!("{y}        {:>9}", zahl(h.total(Some(y))));
                }
            }
        }
        Command::Lots { land, capacity, on } => {
            let api = Api::new(store.clone());
            let p = api::lots::LotParams {
                on: Some(on.unwrap_or_else(today).to_string()),
                land: Some(land),
                capacity: Some(capacity),
                category: None,
            };
            match api::lots::read_lots(&api, &p).await {
                Ok(l) if json => println!("{}", serde_json::to_string(&l).unwrap_or_default()),
                Ok(l) => print!("{}", lots_text(&l)),
                Err(p) => return Ok(problem_exit(&p, "", json)),
            }
        }
        Command::Lot { id, land, capacity, on, category, losakte } => {
            let api = Api::new(store.clone());
            let on = on.unwrap_or_else(today).to_string();
            let p = api::lots::LotParams {
                on: Some(on.clone()),
                land: Some(land),
                capacity: Some(capacity),
                category,
            };
            let a = match api::lots::read_lot(&api, &id, &p).await {
                Ok(a) => a,
                Err(p) => return Ok(problem_exit(&p, "", json)),
            };
            if let Some(path) = losakte {
                let d = api::Dates { on: Some(on), known_at: None };
                match api::lots::read_losakte(&api, &id, &d).await {
                    Ok((_, csv)) => {
                        if let Err(e) = std::fs::write(&path, csv) {
                            eprintln!("{}: {e}", path.display());
                            return Ok(ExitCode::from(2));
                        }
                    }
                    Err(p) => return Ok(problem_exit(&p, "", json)),
                }
                if !json {
                    eprintln!("Losakte: {} ({} Geräte)", path.display(), zahl(u64::from(a.lot.size)));
                }
            }
            if json {
                println!("{}", serde_json::to_string(&a).unwrap_or_default());
            } else {
                print!("{}", lot_text(&a));
            }
        }
        Command::Plans => {
            let api = Api::new(store.clone());
            match api::plans::read_plans(&api).await {
                Ok(l) if json => println!("{}", serde_json::to_string(&l).unwrap_or_default()),
                Ok(l) if l.items.is_empty() => println!("Noch kein Plan."),
                Ok(l) => {
                    for i in &l.items {
                        let progress = match (i.done, i.visits) {
                            (Some(d), Some(v)) => format!("  {d}/{v} Besuche erledigt"),
                            _ => String::new(),
                        };
                        println!(
                            "{:<8} {:<10} {:<36} ab {}{progress}",
                            i.number.as_deref().unwrap_or("Entwurf"),
                            i.state,
                            i.title,
                            i.start
                        );
                    }
                }
                Err(p) => return Ok(problem_exit(&p, "", json)),
            }
        }
        Command::Plan { action } => {
            let api = Api::new(store.clone());
            let shown = match action {
                PlanAction::New {
                    title,
                    reason,
                    scope,
                    start,
                    capacity,
                    compare,
                    separate,
                    target,
                    notice,
                    save,
                } => {
                    let input = api::plans::PlanInput {
                        title,
                        reason,
                        scope: scope.clone(),
                        start,
                        capacity,
                        compare,
                        bundle: Some(!separate),
                        target: target.map(|d| d.to_string()),
                        notice: notice.map(|d| d.to_string()),
                    };
                    if !save {
                        match api::plans::read_preview(&api, input).await {
                            Ok(s) if json => println!("{}", serde_json::to_string(&s).unwrap_or_default()),
                            Ok(s) => {
                                println!("{}", figures_text(&s.figures));
                                print!("{}", schedule_text(&s));
                            }
                            Err(p) => return Ok(problem_exit(&p, &scope, json)),
                        }
                        return Ok(ExitCode::SUCCESS);
                    }
                    api::plans::save(&api, input).await
                }
                PlanAction::Show { id } => api::plans::read_plan(&api, &id).await,
                PlanAction::Commit { id, by } => api::plans::commit_by(&api, &id, &by).await,
                PlanAction::Withdraw { id, by, why } => api::plans::withdraw_by(&api, &id, &by, &why).await,
            };
            match shown {
                Ok(p) if json => println!("{}", serde_json::to_string(&p).unwrap_or_default()),
                Ok(p) => print!("{}", plan_text(&p)),
                Err(p) => return Ok(problem_exit(&p, "", json)),
            }
        }
        Command::Work { action } => return Ok(work(&store, action, json).await),
        Command::Rederive { apply } => {
            let started = std::time::Instant::now();
            let r = store.rederive(apply).await.map_err(err)?;
            if json {
                let ex: Vec<_> = r
                    .examples
                    .iter()
                    .map(|c| json!({"device": c.device, "before": c.before.map(|d| d.to_string()), "after": c.after.map(|d| d.to_string()), "rule_changed": c.rule_changed}))
                    .collect();
                println!(
                    "{}",
                    json!({"checked": r.checked, "changed": r.changed, "earlier": r.earlier, "later": r.later, "applied": r.applied, "examples": ex})
                );
            } else {
                println!(
                    "{} Geräte geprüft in {:.1} s: {} weichen ab ({} früher fällig, {} später).{}",
                    zahl(r.checked),
                    started.elapsed().as_secs_f64(),
                    zahl(r.changed),
                    zahl(r.earlier),
                    zahl(r.later),
                    if r.applied {
                        " Geschrieben."
                    } else if r.changed > 0 {
                        " Nichts geschrieben: --apply schreibt."
                    } else {
                        ""
                    }
                );
                for c in &r.examples {
                    println!(
                        "  {}  {} → {}{}",
                        c.device,
                        de(c.before),
                        de(c.after),
                        if c.rule_changed { "  (Regelstand)" } else { "" }
                    );
                }
            }
            if r.changed > 0 && !apply {
                return Ok(ExitCode::from(1));
            }
        }
        Command::Serve { today, desk, .. } => {
            let allow = match nameplated::delivery::AllowHosts::from_env() {
                Ok(a) => a,
                Err(e) => {
                    eprintln!("{e}");
                    return Ok(ExitCode::from(2));
                }
            };
            if !allow.hosts().is_empty() {
                eprintln!("Unverschlüsselt (http://) erreichbar: {}.", allow.hosts().join(", "));
            }
            let webhook = match nameplated::delivery::Webhook::from_env(&allow) {
                Ok(w) => w,
                Err(e) => {
                    eprintln!("{e}");
                    return Ok(ExitCode::from(2));
                }
            };
            let profiles = match Profiles::load(
                std::env::var_os("NAMEPLATE_PROFILE_DIR").as_deref().map(std::path::Path::new),
            ) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("{e}");
                    return Ok(ExitCode::from(2));
                }
            };
            telemetry::init(me);
            let desk = match Desk::open(&desk) {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("Der Schreibtisch in {} ist nicht lesbar: {e}", desk.display());
                    return Ok(ExitCode::from(2));
                }
            };
            if desk.is_none() {
                eprintln!("Kein gebauter Schreibtisch gefunden (just desk-build); es läuft nur die API.");
            }
            let (readiness, shutdown) = (Readiness::new().expecting(database::PROBE), Shutdown::new());
            database::watch(store.pool().clone(), readiness.clone(), shutdown.clone());
            // Not a readiness probe: a slow receiver must not take the register out of rotation.
            if let Some(hook) = webhook {
                nameplated::delivery::spawn(store.clone(), hook, readiness.clone(), shutdown.clone());
            }
            let sending = match nameplated::work_send::Sender::from_env(&allow) {
                Ok(Some(sender)) => {
                    let origin = sender.origin();
                    eprintln!("Aufträge gehen an {origin}.");
                    nameplated::work_send::spawn(store.clone(), sender, readiness.clone(), shutdown.clone());
                    Some(origin)
                }
                Ok(None) => {
                    eprintln!("Aufträge: Schattenbetrieb, nichts wird gesendet (NAMEPLATE_WORK_URL fehlt).");
                    readiness.inform(nameplated::work_send::INFO, json!({"shadow": true}));
                    None
                }
                Err(e) => {
                    eprintln!("{e}");
                    return Ok(ExitCode::from(2));
                }
            };
            let model = match nameplated::model::Model::from_env() {
                Ok(m) => m.map(std::sync::Arc::new),
                Err(e) => {
                    eprintln!("Das Modell ist nicht einzurichten: {e}");
                    return Ok(ExitCode::from(2));
                }
            };
            if let Some(m) = &model {
                eprintln!(
                    "KI-Vorschläge von {} ({}).",
                    m.name(),
                    if m.processor { "Auftragsverarbeiter" } else { "ohne Fotos und ganze Zeilen" }
                );
            }
            let signed_in = sign_in.is_some();
            let mut server = match Server::new(me, readiness, shutdown).signed_in(sign_in).dev_public(dev) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("{e}");
                    return Ok(ExitCode::from(2));
                }
            };
            if let Some((addr, hooks)) = hooks {
                for path in hooks.paths() {
                    eprintln!("Empfang: http://{addr}{path}");
                }
                server = server.with_hooks(addr, hooks.router(&store));
            }
            let api = Api { store, today, profiles: std::sync::Arc::new(profiles), model, sending };
            server = server.with(api::router(api.clone())).with(nameplated::mcp::router(api));
            if let Some(desk) = desk {
                server = server.with(desk.router());
            }
            let public = public.expect("serve has its address");
            if signed_in {
                eprintln!("Schreibtisch: http://{public}/ (Anmeldung erforderlich für /api und /mcp)");
            } else {
                eprintln!("Schreibtisch: http://{public}/");
            }
            if let Err(e) = server.run(public).await {
                eprintln!("{e}");
                return Ok(ExitCode::from(3));
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
