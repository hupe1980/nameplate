//! One staged row against the device as the register knows it: what differs, and which
//! facts would make the register agree.
//!
//! An empty cell says nothing: it never clears a value. Only the place is different: when
//! the profile maps one, a row without a place says the device is not installed. A changed
//! receipt field becomes one `corrected` fact citing the receipt; a move is a removal and an
//! installation on the new installation day; a removal needs its date. Nothing is dated by
//! guess, and a retired or disposed device is never changed by an import.

use jiff::civil::Date;
use serde::Serialize;
use uuid::Uuid;

use super::{BauartKey, Row};
use crate::Refusal;
use crate::derivation::de;
use crate::register::Content;
use crate::register::device::Device;
use crate::register::ids::ExternalId;

/// How a row relates to the register.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Class {
    /// Not in the register.
    New,
    /// Receipt fields or the installation day differ.
    Changed,
    /// Installed at another place, or installed from stock.
    Moved,
    /// Removed.
    Removed,
    /// As the register knows it.
    Unchanged,
}

impl Class {
    /// The German word.
    pub fn label(self) -> &'static str {
        match self {
            Self::New => "neu",
            Self::Changed => "geändert",
            Self::Moved => "umgezogen",
            Self::Removed => "ausgebaut",
            Self::Unchanged => "unverändert",
        }
    }
}

/// One field before and after.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Change {
    /// The field (`number`, `marking`, `place`, …).
    pub field: &'static str,
    /// What the register knows.
    pub before: Option<String>,
    /// What the file says.
    pub after: Option<String>,
}

/// What one row would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// Its class.
    pub class: Class,
    /// The fields that differ.
    pub changes: Vec<Change>,
    /// The facts' contents with their effective day, in order.
    pub contents: Vec<(Date, Content)>,
}

fn refuse(code: &'static str, field: &str, message: String) -> Refusal {
    Refusal::new(code, field, message)
}

/// Compare `row` with `current` (the device's replay, `None` when the register does not
/// know it). `device` and `bauart` are the ids the facts name: the known device's, or new
/// ones; `current_bauart` is the key of the Bauart the device has now. `places` says whether
/// the profile maps a place. `today` dates a receipt the file does not date.
#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
pub fn reconcile(
    row: &Row,
    places: bool,
    current: Option<(&Device, &BauartKey)>,
    device: Uuid,
    bauart: Uuid,
    today: Date,
) -> Result<Plan, Refusal> {
    let Some((d, current_bauart)) = current else {
        let mut contents = vec![(row.receipt_day(today), row.receipt(device, bauart))];
        if let Some(p) = &row.place {
            contents.push((
                p.installed,
                Content::Installed {
                    device,
                    place: p.place.clone(),
                    role: p.role,
                    building: p.building.clone(),
                },
            ));
            if let Some(r) = row.removed {
                contents.push((r, Content::Removed { device }));
            }
        }
        return Ok(Plan { class: Class::New, changes: Vec::new(), contents });
    };
    let i = &d.identity;
    let mut changes = Vec::new();
    let mut differ = |field: &'static str, before: Option<String>, after: Option<String>| {
        if after.is_some() && before != after {
            changes.push(Change { field, before, after });
            true
        } else {
            false
        }
    };
    let text = |s: &str| Some(s.to_owned());
    let iso = |x: Option<Date>| x.map(|d| d.to_string());
    let mut receipt = false;
    receipt |= differ("bauart", Some(current_bauart.to_string()), Some(row.bauart.to_string()));
    receipt |= differ("number", text(&i.number), text(&row.number));
    receipt |= differ("din", i.din.clone(), row.din.clone());
    receipt |= differ("marking", i.marking.clone(), row.marking.clone());
    receipt |= differ("verified", iso(i.verified), iso(row.verified));
    receipt |= differ("placed_on_market", iso(i.placed_on_market), iso(row.placed_on_market));
    receipt |= differ("received", iso(Some(i.received)), iso(row.received));
    let external = merged(&i.external_ids, &row.external_ids);
    let ids = |e: &[ExternalId]| {
        Some(e.iter().map(|x| format!("{}/{}/{}", x.owner, x.kind, x.id)).collect::<Vec<_>>().join(", "))
    };
    receipt |= differ(
        "external_ids",
        ids(&i.external_ids),
        (external != i.external_ids).then(|| ids(&external)).flatten(),
    );

    let mut contents = Vec::new();
    if receipt {
        let replacement = Content::DeviceReceived {
            device,
            bauart: if current_bauart == &row.bauart { i.bauart } else { bauart },
            serial: i.serial.clone(),
            number: row.number.clone(),
            din: row.din.clone().or_else(|| i.din.clone()),
            marking: row.marking.clone().or_else(|| i.marking.clone()),
            verified: row.verified.or(i.verified),
            placed_on_market: row.placed_on_market.or(i.placed_on_market),
            external_ids: external,
        };
        contents.push((
            row.received.unwrap_or(i.received),
            Content::Corrected { corrects: i.fact, replacement: Some(Box::new(replacement)) },
        ));
    }

    let open = d.installations.iter().find(|x| x.until.is_none());
    let place =
        |p: &crate::register::ids::PlaceKey, r: crate::register::ids::Role| format!("{p} ({})", r.as_str());
    let mut class = if receipt { Class::Changed } else { Class::Unchanged };
    if places {
        match (&row.place, row.removed, open) {
            (Some(p), None, Some(o)) if o.place == p.place && o.role == p.role => {
                if o.from != p.installed {
                    changes.push(Change {
                        field: "installed",
                        before: iso(Some(o.from)),
                        after: iso(Some(p.installed)),
                    });
                    contents.push((
                        p.installed,
                        Content::Corrected {
                            corrects: o.fact,
                            replacement: Some(Box::new(Content::Installed {
                                device,
                                place: p.place.clone(),
                                role: p.role,
                                building: p.building.clone(),
                            })),
                        },
                    ));
                    class = Class::Changed;
                }
            }
            (Some(p), None, Some(o)) => {
                if p.installed <= o.from {
                    return Err(refuse(
                        "place-differs",
                        "installed",
                        format!(
                            "Laut Register seit {} an {}, laut Datei seit {} an {}: ein Umzug muss nach dem letzten Einbau liegen.",
                            de(Some(o.from)),
                            place(&o.place, o.role),
                            de(Some(p.installed)),
                            place(&p.place, p.role)
                        ),
                    ));
                }
                changes.push(Change {
                    field: "place",
                    before: Some(place(&o.place, o.role)),
                    after: Some(place(&p.place, p.role)),
                });
                contents.push((p.installed, Content::Removed { device }));
                contents.push((
                    p.installed,
                    Content::Installed {
                        device,
                        place: p.place.clone(),
                        role: p.role,
                        building: p.building.clone(),
                    },
                ));
                class = Class::Moved;
            }
            (Some(p), None, None) => {
                if d.installations
                    .iter()
                    .any(|x| x.place == p.place && x.role == p.role && x.from == p.installed)
                {
                    // Removed in the register already; the file is behind: say so, change nothing.
                    return Err(refuse(
                        "removal-unknown",
                        "removed",
                        format!(
                            "Laut Register ist das Gerät seit {} ausgebaut; die Datei hat kein Ausbaudatum.",
                            de(d.installations.last().and_then(|x| x.until))
                        ),
                    ));
                }
                changes.push(Change { field: "place", before: None, after: Some(place(&p.place, p.role)) });
                contents.push((
                    p.installed,
                    Content::Installed {
                        device,
                        place: p.place.clone(),
                        role: p.role,
                        building: p.building.clone(),
                    },
                ));
                class = Class::Moved;
            }
            (Some(p), Some(r), Some(o)) if o.place == p.place && o.role == p.role => {
                changes.push(Change { field: "removed", before: None, after: iso(Some(r)) });
                contents.push((r, Content::Removed { device }));
                class = Class::Removed;
            }
            (Some(p), Some(_), Some(o)) => {
                return Err(refuse(
                    "place-differs",
                    "place",
                    format!(
                        "Laut Register ist das Gerät an {}, laut Datei wurde es an {} ausgebaut.",
                        place(&o.place, o.role),
                        place(&p.place, p.role)
                    ),
                ));
            }
            (Some(p), Some(r), None) => {
                let known = d
                    .installations
                    .iter()
                    .any(|x| x.place == p.place && x.role == p.role && x.from == p.installed);
                if !known {
                    changes.push(Change {
                        field: "place",
                        before: None,
                        after: Some(format!("{} bis {}", place(&p.place, p.role), de(Some(r)))),
                    });
                    contents.push((
                        p.installed,
                        Content::Installed {
                            device,
                            place: p.place.clone(),
                            role: p.role,
                            building: p.building.clone(),
                        },
                    ));
                    contents.push((r, Content::Removed { device }));
                    class = Class::Moved;
                }
            }
            (None, Some(r), Some(o)) => {
                if r <= o.from {
                    return Err(refuse(
                        "removed-before-installed",
                        "removed",
                        format!(
                            "Ausgebaut am {} liegt nicht nach dem Einbau am {}.",
                            de(Some(r)),
                            de(Some(o.from))
                        ),
                    ));
                }
                changes.push(Change { field: "removed", before: None, after: iso(Some(r)) });
                contents.push((r, Content::Removed { device }));
                class = Class::Removed;
            }
            (None, None, Some(o)) => {
                return Err(refuse(
                    "removal-unknown",
                    "removed",
                    format!(
                        "Laut Register an {} eingebaut, laut Datei an keinem Platz: es fehlt das Ausbaudatum.",
                        place(&o.place, o.role)
                    ),
                ));
            }
            (None, _, None) => {}
        }
    }
    if !contents.is_empty() && (d.retired.is_some() || d.disposed.is_some()) {
        return Err(refuse(
            "device-retired",
            "",
            format!(
                "Das Gerät ist seit {} {}; ein Import ändert es nicht mehr.",
                de(d.disposed.or(d.retired)),
                if d.disposed.is_some() { "entsorgt" } else { "ausgesondert" }
            ),
        ));
    }
    if receipt && class == Class::Unchanged {
        class = Class::Changed;
    }
    Ok(Plan { class, changes, contents })
}

/// The device's external ids with the row's: an id of the same owner and kind is replaced.
fn merged(current: &[ExternalId], row: &[ExternalId]) -> Vec<ExternalId> {
    let mut out: Vec<ExternalId> = current
        .iter()
        .filter(|c| !row.iter().any(|r| r.owner == c.owner && r.kind == c.kind))
        .cloned()
        .collect();
    out.extend(row.iter().cloned());
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::super::{Profile, stage};
    use super::*;
    use crate::register::device::Bauart;
    use crate::register::{Fact, ids::Flag};

    const HEAD: &str = "flag;designation;row;serial;number;marking;place;installed;removed\n";

    fn row(cells: &str) -> super::super::Row {
        let s =
            stage(&Profile::built_in("standard").unwrap(), format!("{HEAD}{cells}\n").as_bytes()).unwrap();
        assert!(s.refusals.is_empty(), "{:?}", s.refusals);
        s.rows.into_iter().next().unwrap()
    }

    fn device(cells: &str, today: Date) -> (Device, BauartKey) {
        let r = row(cells);
        let plan = reconcile(&r, true, None, Uuid::from_u128(9), Uuid::from_u128(8), today).unwrap();
        let facts: Vec<Fact> = plan
            .contents
            .into_iter()
            .enumerate()
            .map(|(n, (effective, content))| Fact {
                id: Uuid::from_u128(100 + n as u128),
                recorded_at: jiff::Timestamp::UNIX_EPOCH,
                effective,
                source: "t".into(),
                content,
            })
            .collect();
        let b = Bauart {
            id: Uuid::from_u128(8),
            flag: Flag::parse("EMH", "f").unwrap(),
            designation: "eHZ".into(),
            approval: None,
            frist: None,
            exempt: None,
        };
        (Device::replay(Uuid::from_u128(9), &facts, |_| Some(&b)).unwrap(), r.bauart)
    }

    fn plan(have: &str, file: &str) -> Result<Plan, Refusal> {
        let today = jiff::civil::date(2026, 12, 7);
        let (d, k) = device(have, today);
        reconcile(&row(file), true, Some((&d, &k)), d.id, Uuid::from_u128(8), today)
    }

    const BASE: &str = "EMH;eHZ;6.3;1;Z-1;M19;GP-1;01.03.2024;";

    #[test]
    fn same_row_is_unchanged() {
        let p = plan(BASE, BASE).unwrap();
        assert_eq!((p.class, p.contents.len()), (Class::Unchanged, 0));
        // An empty cell says nothing.
        assert_eq!(plan(BASE, "EMH;eHZ;6.3;1;Z-1;;GP-1;01.03.2024;").unwrap().class, Class::Unchanged);
    }

    #[test]
    fn a_new_number_corrects_the_receipt() {
        let p = plan(BASE, "EMH;eHZ;6.3;1;Z-9;M19;GP-1;01.03.2024;").unwrap();
        assert_eq!(p.class, Class::Changed);
        assert_eq!(
            p.changes,
            [Change { field: "number", before: Some("Z-1".into()), after: Some("Z-9".into()) }]
        );
        assert!(matches!(&p.contents[0].1, Content::Corrected { corrects, replacement: Some(r) }
            if *corrects == Uuid::from_u128(100) && matches!(&**r, Content::DeviceReceived { number, marking, .. } if number == "Z-9" && marking.as_deref() == Some("M19"))));
    }

    #[test]
    fn moves_removals_and_their_refusals() {
        let p = plan(BASE, "EMH;eHZ;6.3;1;Z-1;M19;GP-2;01.10.2026;").unwrap();
        assert_eq!(p.class, Class::Moved);
        assert!(matches!(p.contents[..], [(_, Content::Removed { .. }), (_, Content::Installed { .. })]));
        let p = plan(BASE, "EMH;eHZ;6.3;1;Z-1;M19;GP-1;01.03.2024;15.10.2026").unwrap();
        assert_eq!((p.class, p.contents[0].0), (Class::Removed, jiff::civil::date(2026, 10, 15)));
        assert_eq!(plan(BASE, "EMH;eHZ;6.3;1;Z-1;M19;;;").unwrap_err().code, "removal-unknown");
        assert_eq!(plan(BASE, "EMH;eHZ;6.3;1;Z-1;M19;GP-2;01.01.2024;").unwrap_err().code, "place-differs");
        let p = plan(BASE, "EMH;eHZ;6.3;1;Z-1;M19;GP-1;22.02.2024;").unwrap();
        assert_eq!(p.changes[0].field, "installed");
        assert!(
            matches!(&p.contents[0], (d, Content::Corrected { corrects, .. }) if *d == jiff::civil::date(2024, 2, 22) && *corrects == Uuid::from_u128(101))
        );
    }

    #[test]
    fn stock_gets_installed() {
        let p = plan("EMH;eHZ;6.3;1;Z-1;M19;;;", BASE).unwrap();
        assert_eq!(p.class, Class::Moved);
        assert!(matches!(p.contents[..], [(_, Content::Installed { .. })]));
    }
}
