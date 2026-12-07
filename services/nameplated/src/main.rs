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
use nameplated::musterstadt::{self, Plan};
use nameplated::store::{DueQuery, Error, Store};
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
    /// The due list, oldest first.
    Due {
        /// Only what falls due in this year.
        #[arg(long, conflicts_with = "until")]
        year: Option<i16>,
        /// Everything due from the Stichtag up to this day (default: the end of its year).
        #[arg(long)]
        until: Option<Date>,
        /// Only what is overdue on the Stichtag.
        #[arg(long)]
        overdue: bool,
        /// The Stichtag (default: today in Berlin).
        #[arg(long)]
        on: Option<Date>,
        /// Continue with the `next_cursor` of the previous page.
        #[arg(long)]
        cursor: Option<String>,
        /// Devices per page.
        #[arg(long, default_value_t = 50)]
        limit: u32,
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
    /// Derive every Frist again: a dry run reports, `--apply` writes.
    Rederive {
        #[arg(long)]
        apply: bool,
    },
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

fn today() -> Date {
    Timestamp::now()
        .to_zoned_datetime(jiff::tz::TimeZone::get("Europe/Berlin").unwrap_or(jiff::tz::TimeZone::UTC))
        .date()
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
        Store::apply_schema(&owner).await.map_err(err)?;
        println!("Schema angelegt.");
        return Ok(ExitCode::SUCCESS);
    }
    // SR-011: until there is sign-in, the desk is for this machine only; refused before
    // anything connects.
    let public = match &cli.command {
        Command::Serve { bind, .. } => {
            match bind
                .map_or_else(|| serve::public_address("127.0.0.1:8080"), Ok)
                .and_then(serve::loopback_only)
            {
                Ok(a) => Some(a),
                Err(e) => {
                    eprintln!("{e}");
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
        Command::Schema => unreachable!("handled above"),
        Command::Seed { scale, seed, on } => {
            let on = on.unwrap_or_else(today);
            let started = std::time::Instant::now();
            let estate = musterstadt::generate(Plan { scale, seed, on });
            let loaded = musterstadt::load(&store, &estate).await.map_err(err)?;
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
                if let Some(r) = &v.frist.reason {
                    println!("  {r}");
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
        Command::Due { year, until, overdue, on, cursor, limit } => {
            let on = on.unwrap_or_else(today);
            let (from, until) = match (overdue, year, until) {
                (true, ..) => (None, on.yesterday().unwrap_or(on)),
                (false, Some(y), _) => (Date::new(y, 1, 1).ok(), Date::new(y, 12, 31).unwrap_or(on)),
                (false, None, Some(u)) => (Some(on), u),
                (false, None, None) => (Some(on), Date::new(on.year(), 12, 31).unwrap_or(on)),
            };
            let after = cursor.and_then(|a| {
                let (d, id) = a.split_once('_')?;
                Some((d.parse().ok()?, id.parse().ok()?))
            });
            let q = DueQuery { on, from, until, installed: false, bauart: None, after, limit };
            let rows = store.due(&q).await.map_err(err)?;
            let next = (rows.len() == limit as usize)
                .then(|| rows.last())
                .flatten()
                .map(|l| format!("{}_{}", l.due, l.device));
            if json {
                let items: Vec<_> = rows
                    .iter()
                    .map(|r| json!({"device": r.device, "number": r.number, "bauart": r.designation, "due": r.due.to_string(), "status": r.status.as_str(), "place": r.place.as_ref().map(|p| &p.0)}))
                    .collect();
                println!("{}", json!({"items": items, "next_cursor": next}));
            } else {
                for r in &rows {
                    println!(
                        "{}  {:<12} {:<22} {:<18} {}",
                        de(Some(r.due)),
                        r.number,
                        r.designation,
                        r.status.label(),
                        r.place.as_ref().map_or("auf Lager", |p| p.0.as_str())
                    );
                }
                if let Some(n) = next {
                    println!("… weiter mit --cursor {n}");
                }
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
            let webhook = match nameplated::delivery::Webhook::from_env() {
                Ok(w) => w,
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
            let api = Api { store, today };
            let mut server = Server::new(me, readiness, shutdown)
                .with(api::router(api.clone()))
                .with(nameplated::mcp::router(api));
            if let Some(desk) = desk {
                server = server.with(desk.router());
            }
            let public = public.expect("serve has its address");
            eprintln!("Schreibtisch: http://{public}/");
            if let Err(e) = server.run(public).await {
                eprintln!("{e}");
                return Ok(ExitCode::from(3));
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
