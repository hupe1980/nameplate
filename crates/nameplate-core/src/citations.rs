//! Every sentence the rule shows as law, verbatim.
//!
//! Each [`Citation`] names its paragraph and the primary text it was copied from
//! (gesetze-im-internet.de and the GM-VA SPV of 07.11.2023, fetched 06.12.2026). The
//! quotes are copied, never typed; the Anlage 7 rows were generated from the table.

use metering::vee::eichfrist::Messgeraet;

use crate::derivation::Citation;

const MESSEV_34: &str = "de-messev-34";
const MESSEV_35: &str = "de-messev-35";
const MESSEV_14_TEXT: &str = "de-messev-14";
const MESSEG_37: &str = "de-messeg-37";
const MESSEG_38: &str = "de-messeg-38";
const GM_VA_SPV: &str = "de-gm-va-spv-2023-11-07-auszug";
const MSBG_37: &str = "de-msbg-37";
const ANLAGE_7_TEXT: &str = "de-messev-anlage-7";
const MSBG_25: &str = "de-msbg-25";
const TR_03109_4: &str = "de-bsi-tr-03109-4";

/// Where a citation's wording stands, so the Regelwächter can check it every week.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Source {
    /// The short name a [`Citation`] carries.
    pub id: &'static str,
    /// What it is, in German.
    pub title: &'static str,
    /// Where it is published.
    pub url: &'static str,
    /// For a PDF, the SHA-256 of the file the quotes were copied from: a PDF is compared by
    /// its digest, an HTML page by every quote it must contain.
    pub sha256: Option<&'static str>,
}

/// Every source a citation names.
pub const SOURCES: [Source; 10] = [
    Source {
        id: MESSEV_14_TEXT,
        title: "Mess- und Eichverordnung, § 14",
        url: "https://www.gesetze-im-internet.de/messev/__14.html",
        sha256: None,
    },
    Source {
        id: MESSEV_34,
        title: "Mess- und Eichverordnung, § 34",
        url: "https://www.gesetze-im-internet.de/messev/__34.html",
        sha256: None,
    },
    Source {
        id: MESSEV_35,
        title: "Mess- und Eichverordnung, § 35",
        url: "https://www.gesetze-im-internet.de/messev/__35.html",
        sha256: None,
    },
    Source {
        id: ANLAGE_7_TEXT,
        title: "Mess- und Eichverordnung, Anlage 7",
        url: "https://www.gesetze-im-internet.de/messev/anlage_7.html",
        sha256: None,
    },
    Source {
        id: MESSEG_37,
        title: "Mess- und Eichgesetz, § 37",
        url: "https://www.gesetze-im-internet.de/messeg/__37.html",
        sha256: None,
    },
    Source {
        id: MESSEG_38,
        title: "Mess- und Eichgesetz, § 38",
        url: "https://www.gesetze-im-internet.de/messeg/__38.html",
        sha256: None,
    },
    Source {
        id: MSBG_37,
        title: "Messstellenbetriebsgesetz, § 37",
        url: "https://www.gesetze-im-internet.de/messbg/__37.html",
        sha256: None,
    },
    Source {
        id: GM_VA_SPV,
        title: "GM-VA SPV, Stand 07.11.2023 (Vollzugsbehörden, über die DAM)",
        url: "https://dam-germany.de/?qs_fileControl=E7DCE935DA620722FEB90DE28A47E5AADD4586E6&qs_fileId=143&qs_lastModified=1711540904700&qs_servlet=downloadIxServlet&rq_RecId=3237",
        sha256: Some("eb7f814d9ddb5498e6b56d861483023a737587db63dab19f8e9950942fa5f519"),
    },
    Source {
        id: MSBG_25,
        title: "Messstellenbetriebsgesetz, § 25",
        url: "https://www.gesetze-im-internet.de/messbg/__25.html",
        sha256: None,
    },
    Source {
        id: TR_03109_4,
        title: "BSI TR-03109-4, Smart Metering PKI",
        url: "https://www.bsi.bund.de/SharedDocs/Downloads/DE/BSI/Publikationen/TechnischeRichtlinien/TR03109/TR-03109-4_PKI.pdf?__blob=publicationFile&v=3",
        sha256: Some("9211ed5e16500007f6b47751074061b9025a3a997f5ebdfffd53f36ca57ee459"),
    },
];

/// The source by its short name.
pub fn source(id: &str) -> Option<&'static Source> {
    SOURCES.iter().find(|s| s.id == id)
}

/// MessEV § 34 Abs. 1 Satz 1 Nr. 2: a period set by an old PTB approval.
pub const MESSEV_34_1_NR2: Citation = Citation {
    reference: "MessEV § 34 Abs. 1 Satz 1 Nr. 2",
    wording: "in einer bis zum Ablauf des 31. Dezember 2014 erteilten Bauartzulassung der Physikalisch-Technischen Bundesanstalt.",
    source: MESSEV_34,
};
/// MessEV § 34 Abs. 1 Satz 2: the day of Eichung starts the period.
pub const MESSEV_34_1_2: Citation = Citation {
    reference: "MessEV § 34 Abs. 1 Satz 2",
    wording: "Soweit nicht die Eichfrist nach § 37 Absatz 1 Satz 2 des Mess- und Eichgesetzes beginnt, ist für den Fristbeginn auf den Tag der Eichung abzustellen.",
    source: MESSEV_34,
};
/// MessEV § 34 Abs. 1 Satz 3: a late re-verification chains from the old end.
pub const MESSEV_34_1_3: Citation = Citation {
    reference: "MessEV § 34 Abs. 1 Satz 3",
    wording: "Wird ein Messgerät nach Ablauf der Eichfrist geeicht, beginnt die neue Eichfrist mit Ablauf der vorausgegangenen Eichfrist.",
    source: MESSEV_34,
};
/// MessEV § 34 Abs. 1 Satz 4: proven disuse restarts on the day of Eichung.
pub const MESSEV_34_1_4: Citation = Citation {
    reference: "MessEV § 34 Abs. 1 Satz 4",
    wording: "Wenn ein Messgerät nach Ablauf der Eichfrist nachweislich länger als ein Jahr nicht verwendet wurde, ist für den erneuten Fristbeginn auf den Tag der Eichung abzustellen.",
    source: MESSEV_34,
};
/// MessEV § 34 Abs. 2 Satz 1: a period of a year or more ends at the year end.
pub const MESSEV_34_2_1: Citation = Citation {
    reference: "MessEV § 34 Abs. 2 Satz 1",
    wording: "Unabhängig von dem nach Absatz 1 sich ergebenden rechnerischen Ende der Eichfrist endet diese bei Eichfristen, die mindestens ein Jahr betragen, erst mit dem Ende des Jahres, in dem die Frist rechnerisch endet.",
    source: MESSEV_34,
};
/// MessEV § 34 Abs. 2 Satz 2: placing on the market presumed in the marking year.
pub const MESSEV_34_2_2: Citation = Citation {
    reference: "MessEV § 34 Abs. 2 Satz 2",
    wording: "Es wird vermutet, dass das Messgerät in dem Jahr in Verkehr gebracht wurde, in dem es nach § 14 gekennzeichnet wurde.",
    source: MESSEV_34,
};
/// MessEV § 34 Abs. 3 Satz 1: a period under twelve months ends at the month end.
pub const MESSEV_34_3_1: Citation = Citation {
    reference: "MessEV § 34 Abs. 3 Satz 1",
    wording: "Unabhängig von dem nach Absatz 1 sich ergebenden rechnerischen Ende der Eichfrist endet diese bei Eichfristen, die weniger als zwölf Monate betragen, mit dem Ablauf des Kalendermonats, in dem die Frist rechnerisch endet.",
    source: MESSEV_34,
};
/// MessEV § 34 Abs. 3 Satz 2: under twelve months, placed at the end of the marking year.
pub const MESSEV_34_3_2: Citation = Citation {
    reference: "MessEV § 34 Abs. 3 Satz 2",
    wording: "Es wird vermutet, dass das Messgerät zum Ende des Jahres in Verkehr gebracht wurde, in dem es nach § 14 gekennzeichnet wurde.",
    source: MESSEV_34,
};
/// MessEV § 14: the marking carries the last two digits of the year.
pub const MESSEV_14: Citation = Citation {
    reference: "MessEV § 14 Abs. 1 Nr. 2, Abs. 4 Nr. 2",
    wording: "den beiden letzten Ziffern der Jahreszahl des Jahres, in dem die Kennzeichnung angebracht wurde",
    source: MESSEV_14_TEXT,
};
/// MessEG § 37 Abs. 1 Satz 1 Nr. 1: no use after the Eichfrist has run out.
pub const MESSEG_37_1_1_NR1: Citation = Citation {
    reference: "MessEG § 37 Abs. 1 Satz 1 Nr. 1",
    wording: "Messgeräte dürfen nicht ungeeicht verwendet werden, nachdem die in der Rechtsverordnung nach § 41 Absatz 1 Nummer 6 bestimmte Eichfrist abgelaufen ist",
    source: MESSEG_37,
};
/// MessEG § 37 Abs. 1 Satz 1 Nr. 2: no use after an early end.
pub const MESSEG_37_1_1_NR2: Citation = Citation {
    reference: "MessEG § 37 Abs. 1 Satz 1 Nr. 2",
    wording: "Messgeräte dürfen nicht ungeeicht verwendet werden, wenn die Eichfrist nach Absatz 2 vorzeitig endet.",
    source: MESSEG_37,
};
/// MessEV § 34 Abs. 1 Satz 1: two years unless Anlage 7 or an old approval says otherwise.
pub const MESSEV_34_1_1: Citation = Citation {
    reference: "MessEV § 34 Abs. 1 Satz 1",
    wording: "Die Eichfrist eines Messgeräts beträgt zwei Jahre, soweit nicht etwas anderes bestimmt ist",
    source: MESSEV_34,
};
/// MessEG § 37 Abs. 1 Satz 2: a conformity-assessed device starts with its placing on the market.
pub const MESSEG_37_1_2: Citation = Citation {
    reference: "MessEG § 37 Abs. 1 Satz 2",
    wording: "Für Messgeräte, die nach den Vorschriften des Abschnitts 2 in Verkehr gebracht wurden, beginnt die Eichfrist mit dem Inverkehrbringen",
    source: MESSEG_37,
};
/// MessEG § 37 Abs. 2 Satz 1 Nr. 1–5: the grounds for an early end, by number.
pub const MESSEG_37_2: [Citation; 5] = [
    Citation {
        reference: "MessEG § 37 Abs. 2 Satz 1 Nr. 1",
        wording: "das Messgerät die wesentlichen Anforderungen im Sinne des § 6 Absatz 2 nicht erfüllt",
        source: MESSEG_37,
    },
    Citation {
        reference: "MessEG § 37 Abs. 2 Satz 1 Nr. 2",
        wording: "ein Eingriff vorgenommen wird, der Einfluss auf die messtechnischen Eigenschaften des Messgeräts haben kann oder dessen Verwendungsbereich erweitert oder beschränkt",
        source: MESSEG_37,
    },
    Citation {
        reference: "MessEG § 37 Abs. 2 Satz 1 Nr. 3",
        wording: "die vorgeschriebene Bezeichnung des Messgeräts geändert oder eine unzulässige Bezeichnung, Aufschrift, Messgröße, Einteilung oder Hervorhebung einer Einteilung angebracht wird",
        source: MESSEG_37,
    },
    Citation {
        reference: "MessEG § 37 Abs. 2 Satz 1 Nr. 4",
        wording: "die in einer Rechtsverordnung nach § 30 Nummer 4 oder § 41 Absatz 1 Nummer 6 vorgeschriebenen Kennzeichen unkenntlich, entwertet oder vom Messgerät entfernt sind",
        source: MESSEG_37,
    },
    Citation {
        reference: "MessEG § 37 Abs. 2 Satz 1 Nr. 5",
        wording: "das Messgerät mit einer Einrichtung verbunden wird, deren Anfügung nicht zulässig ist",
        source: MESSEG_37,
    },
];
/// MessEG § 38 Satz 1: a timely application covers the device until the check.
pub const MESSEG_38_1: Citation = Citation {
    reference: "MessEG § 38 Satz 1",
    wording: "Hat der Verwender die Eichung mindestens zehn Wochen vor Ablauf der Eichfrist beantragt und das zur Eichung seinerseits Erforderliche getan oder angeboten, steht das Messgerät trotz des Ablaufs der Eichfrist bis zum Zeitpunkt der behördlichen Überprüfung einem geeichten Messgerät gleich.",
    source: MESSEG_38,
};
/// MessEV § 35 Satz 3 Nr. 7: start early enough to replace the whole lot.
pub const MESSEV_35_NR7: Citation = Citation {
    reference: "MessEV § 35 Satz 3 Nr. 7",
    wording: "das Stichprobenverfahren so rechtzeitig begonnen wurde, dass alle Messgeräte des Loses vor Beendigung der Eichfrist ersetzt werden könnten, sofern der Nachweis der Messrichtigkeit im Rahmen des Stichprobenverfahrens nicht gelingt.",
    source: MESSEV_35,
};
/// MessEV § 35 Satz 5: the application window.
pub const MESSEV_35_APPLICATION: Citation = Citation {
    reference: "MessEV § 35 Satz 5",
    wording: "Ein Antrag auf Verlängerung kann frühestens zwei Jahre vor Ablauf der Eichfrist gestellt werden.",
    source: MESSEV_35,
};
/// GM-VA SPV 1: each meter replaceable before its own end.
pub const GMVA_1_RESPECTIVE: Citation = Citation {
    reference: "GM-VA SPV 1",
    wording: "bei Nichterfüllung der Anforderungen alle Messgeräte des Loses vor Beendigung der jeweiligen Eichfrist ersetzt werden können.",
    source: GM_VA_SPV,
};
/// GM-VA SPV 1: up to a month of coordination between the authorities.
pub const GMVA_1_COORDINATION: Citation = Citation {
    reference: "GM-VA SPV 1",
    wording: "Hierbei ist zu beachten, dass das Abstimmungsverfahren unter den zuständigen Behörden bis zu einem Monat dauern kann.",
    source: GM_VA_SPV,
};
/// GM-VA SPV 1: the extension starts at the end of the year testing began.
pub const GMVA_1_EXTENSION: Citation = Citation {
    reference: "GM-VA SPV 1",
    wording: "Die Verlängerung der Eichfrist von Messgeräten eines Loses, welches das Stichprobenverfahren bestanden hat, beginnt mit Ablauf des Kalenderjahres in dem die messtechnischen Prüfungen begonnen wurden.",
    source: GM_VA_SPV,
};
/// GM-VA SPV 1: the authority decides by Bescheid.
pub const GMVA_1_BESCHEID: Citation = Citation {
    reference: "GM-VA SPV 1",
    wording: "Die verfahrensführende Behörde verlängert durch einen schriftlichen Bescheid die Eichfrist derjenigen Messgeräte, die in dem Los zusammengefasst sind.",
    source: GM_VA_SPV,
};
/// GM-VA SPV 4: spread, plans and extensions depend on the category.
pub const GMVA_4: Citation = Citation {
    reference: "GM-VA SPV 4",
    wording: "sind in Abhängigkeit von den drei nachfolgenden Messgerätekategorien festgelegt",
    source: GM_VA_SPV,
};
/// GM-VA SPV 4.1, 4.2, 4.3: the three categories.
pub const GMVA_CATEGORY: [Citation; 3] = [
    Citation {
        reference: "GM-VA SPV 4.1",
        wording: "Mechanische Messgeräte und elektronische Bestandsmessgeräte",
        source: GM_VA_SPV,
    },
    Citation {
        reference: "GM-VA SPV 4.2",
        wording: "Elektronische Messgeräte ohne bestandenes Qualifikationsverfahren oder ohne Nachweis der Messbeständigkeit",
        source: GM_VA_SPV,
    },
    Citation {
        reference: "GM-VA SPV 4.3",
        wording: "Elektronische Messgeräte mit bestandenem Qualifikationsverfahren und Nachweis der Messbeständigkeit",
        source: GM_VA_SPV,
    },
];
/// GM-VA SPV 7.2.1: electricity, removal to test.
pub const GMVA_7_2_1: Citation = Citation {
    reference: "GM-VA SPV 7.2.1",
    wording: "Zwischen Ausbau und Prüfung der Messgeräte dürfen nicht mehr als 6 Monate liegen.",
    source: GM_VA_SPV,
};
/// GM-VA SPV 7.2.2 (gas) and 7.2.3 (water): removal to test.
pub const GMVA_7_2_2: Citation = Citation {
    reference: "GM-VA SPV 7.2.2, 7.2.3",
    wording: "Zwischen Ausbau und Prüfung der Messgeräte dürfen nicht mehr als 28 Kalendertage liegen.",
    source: GM_VA_SPV,
};
/// GM-VA SPV 7.2.4: heat flow sensors, removal to test.
pub const GMVA_7_2_4: Citation = Citation {
    reference: "GM-VA SPV 7.2.4",
    wording: "Zwischen Ausbau und Prüfung der Durchflusssensoren dürfen nicht mehr als 28 Kalendertage liegen.",
    source: GM_VA_SPV,
};
/// GM-VA SPV 7.2.5: add-ons, removal to test.
pub const GMVA_7_2_5: Citation = Citation {
    reference: "GM-VA SPV 7.2.5",
    wording: "Zwischen Ausbau und Prüfung der Zusatzeinrichtungen dürfen nicht mehr als 6 Monate liegen.",
    source: GM_VA_SPV,
};
/// GM-VA SPV Anhang 2 Tabelle 1.
pub const GMVA_ANNEX_2_T1: Citation = Citation {
    reference: "GM-VA SPV Anhang 2 Tabelle 1",
    wording: "Tabelle 1: Einfach-Stichprobenprüfung",
    source: GM_VA_SPV,
};
/// GM-VA SPV Anhang 2 Tabelle 2.
pub const GMVA_ANNEX_2_T2: Citation = Citation {
    reference: "GM-VA SPV Anhang 2 Tabelle 2",
    wording: "Tabelle 2: Doppel-Stichprobenprüfung",
    source: GM_VA_SPV,
};
/// GM-VA SPV Anhang 3: the LQ value must lie below p.
pub const GMVA_ANNEX_3_LQ: Citation = Citation {
    reference: "GM-VA SPV Anhang 3",
    wording: "Der in den Tabellen heranzuziehende LQ-Wert (zurückzuweisende Qualitätsgrenzlage) muss kleiner sein als der maximal erlaubte Anteil der fehlerhaften Messgeräte im Los zum Zeitpunkt der Stichprobenprüfung",
    source: GM_VA_SPV,
};
/// GM-VA SPV Anhang 3, Hinweis: lots of 50 or fewer cannot be sampled.
pub const GMVA_LOS_50: Citation = Citation {
    reference: "GM-VA SPV Anhang 3, Hinweis",
    wording: "Bei Losen mit einem Losumfang ≤ 50 Messgeräten ist eine Stichprobenprüfung nicht möglich.",
    source: GM_VA_SPV,
};
/// GM-VA SPV Anhang 7: the federal Losnummer.
pub const GMVA_ANNEX_7: Citation = Citation {
    reference: "GM-VA SPV Anhang 7",
    wording: "Die verfahrensführende Behörde ordnet jedem Los eine bundeseinheitliche Losnummer zu",
    source: GM_VA_SPV,
};

/// The 32 Anlage 7 rows nameplate holds: `metering`'s kind, a short German label, and the row
/// as it stands in MessEV Anlage 7 (i. d. F. vom 11.12.2024). Generated from the stored text.
pub(crate) const ANLAGE_7: [(Messgeraet, Citation); 32] = [
    (
        Messgeraet::Kaltwasserzaehler,
        Citation {
            reference: "MessEV Anlage 7 Nr. 5.5.1",
            wording: "Wasserzähler für Kaltwasser und ihre mechanischen Zusatzeinrichtungen mit Ausnahme der Einrichtungen nach Nummer 5.5.5",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::Warmwasserzaehler,
        Citation {
            reference: "MessEV Anlage 7 Nr. 5.5.2",
            wording: "Wasserzähler für Warmwasser mit Ausnahme der Zähler nach Nummer 5.5.4",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::WasserZusatzeinrichtung,
        Citation {
            reference: "MessEV Anlage 7 Nr. 5.5.3",
            wording: "elektronische Zusatzeinrichtungen für Wasserzähler (Kalt- und Warmwasser), sofern diese netzbetrieben sind und bei batteriebetriebenen Geräten die Lebensdauer der Batterie mindestens für diesen Zeitraum ausreicht oder ein Batteriewechsel ohne Verletzung von Kennzeichen möglich ist mit Ausnahme der Einrichtungen nach Nummer 6.8",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::Kondensatwasserzaehler,
        Citation {
            reference: "MessEV Anlage 7 Nr. 5.5.4",
            wording: "Kondensatwasserzähler",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::WasserMesswertuebertragung,
        Citation {
            reference: "MessEV Anlage 7 Nr. 5.5.5",
            wording: "Einrichtungen zur Messwertübertragung einschließlich der zugehörigen Messwertgeber an Wasserzählern",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::Gaszaehler,
        Citation {
            reference: "MessEV Anlage 7 Nr. 5.6.1",
            wording: "Gaszähler, ausgenommen Wirkdruckgaszähler, soweit nicht unter den Nummern 5.6.2 bis 5.6.13 dieser Anlage etwas anderes festgelegt ist",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::GaszaehlerKlein,
        Citation {
            reference: "MessEV Anlage 7 Nr. 5.6.2",
            wording: "Balgengaszähler mit einem maximalen Durchfluss von 10 m3/h oder kleiner sowie Turbinenradgaszähler mit dauergeschmierten Lagern der Turbinenradwelle (ohne Schmierungseinrichtung) sowie Ultraschallgaszähler mit einem maximalen Durchfluss von mindestens 1 600 m3/h",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::GaszaehlerMittel,
        Citation {
            reference: "MessEV Anlage 7 Nr. 5.6.3",
            wording: "Balgengaszähler mit einem maximalen Durchfluss von über 10 m3/h und kleiner 25 m3/h, Turbinenradgaszähler mit Schmierungseinrichtung mit einem maximalen Durchfluss von 4 000 m3/h und kleiner sowie Wirbelgaszähler",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::GaszaehlerGross,
        Citation {
            reference: "MessEV Anlage 7 Nr. 5.6.4",
            wording: "Balgen- und Drehkolbengaszähler mit einem maximalen Durchfluss von 25 m³/h bis 1 600 m³/h",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::TurbinenradgaszaehlerGross,
        Citation {
            reference: "MessEV Anlage 7 Nr. 5.6.5",
            wording: "Turbinenradgaszähler mit Schmierungseinrichtung mit einem maximalen Durchfluss von über 4 000 m3/h bis kleiner 16 000 m3/h",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::GaszaehlerSehrGross,
        Citation {
            reference: "MessEV Anlage 7 Nr. 5.6.6",
            wording: "Drehkolbengaszähler mit einem maximalen Durchfluss von über 1 600 m3/h sowie Turbinenradgaszähler mit Schmierungseinrichtung mit einem maximalen Durchfluss von 16 000 m3/h und größer",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::GaszaehlerMitVergleichszaehler,
        Citation {
            reference: "MessEV Anlage 7 Nr. 5.6.7",
            wording: "Drehkolbengaszähler, Turbinenradgaszähler, Wirbelgaszähler und Ultraschallgaszähler im geschäftlichen Verkehr zwischen gleichbleibenden Partnern mit einem maximalen Durchfluss von mindestens 1 600 m3/h Gas im Betriebszustand, wenn ein Vergleichszähler eingebaut ist, der zu Vergleichsmessungen in Reihe geschaltet werden kann, oder wenn in Dauerreihenschaltung ein Vergleichszähler mit unterschiedlichen physikalischen Messverfahren eingebaut ist oder zwei Ultraschallgaszähler mit unterschiedlicher Reaktion auf Strömungseinflüsse eingebaut sind, unter der Voraussetzung, dass Vergleichsmessungen bei der ersten Inbetriebnahme und nachfolgend mindestens einmal jährlich ausgeführt werden, deren Ergebnisse keine Veränderungen der Abweichungen von mehr als der Hälfte der Eichfehlergrenzen gegenüber den bei der Inbetriebnahme festgestellten Abweichungen zeigen",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::Wirkdruckgaszaehler,
        Citation {
            reference: "MessEV Anlage 7 Nr. 5.6.8",
            wording: "Wirkdruckgaszähler, wenn ein Filter vorgeschaltet ist, das durch Differenzdruckmessung mit Maximumanzeige überwacht wird, oder Wirkdruckgaszähler ohne Filter, wenn die Blenden mindestens nach 2 Jahren von einer Eichbehörde oder einer staatlich anerkannten Prüfstelle überprüft werden und keine Beschädigungen oder Verschmutzungen aufweisen",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::Mengenumwerter,
        Citation {
            reference: "MessEV Anlage 7 Nr. 5.6.9",
            wording: "Temperatur-, Zustands- und Dichte-Mengenumwerter für Gase",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::GasZusatzeinrichtungMechanisch,
        Citation {
            reference: "MessEV Anlage 7 Nr. 5.6.10",
            wording: "mechanische Zusatzeinrichtungen für Gasmessgeräte mit Ausnahme der Gebergeräte und der Schalteinrichtungen",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::GasZusatzeinrichtungElektronisch,
        Citation {
            reference: "MessEV Anlage 7 Nr. 5.6.11",
            wording: "elektronische Zusatzeinrichtungen für Gasmessgeräte, sofern diese netzbetrieben sind und bei batteriebetriebenen Geräten die Lebensdauer der Batterie mindestens für diesen Zeitraum ausreicht oder ein Batteriewechsel ohne Verletzung von Kennzeichen möglich ist mit Ausnahme der Einrichtungen nach Nummer 6.8",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::GasGebergeraet,
        Citation {
            reference: "MessEV Anlage 7 Nr. 5.6.12",
            wording: "Gebergeräte für Gasmessgeräte und für deren Zusatzeinrichtungen",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::GasUmschalteinrichtung,
        Citation {
            reference: "MessEV Anlage 7 Nr. 5.6.13",
            wording: "Umschalt- und Zuschalteinrichtungen für Gaszähler",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::Induktionszaehler,
        Citation {
            reference: "MessEV Anlage 7 Nr. 6.1",
            wording: "Elektrizitätszähler in der Ausführung als Einphasen- und Mehrphasen-Wechselstromzähler mit Induktionsmesswerk einschließlich Doppeltarifzähler, mit Ausnahme der Zähler nach Nummer 6.2",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::InduktionszaehlerSonderbauart,
        Citation {
            reference: "MessEV Anlage 7 Nr. 6.2",
            wording: "Elektrizitätszähler in der Ausführung als Einphasen- und Mehrphasen-Wechselstromzähler mit Induktionsmesswerk als Messwandlerzähler, als mechanische Mehrtarif-, Maximum- und Überverbrauchszähler sowie mechanische Zusatzeinrichtungen für Elektrizitätszähler",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::ElektronischerZaehler,
        Citation {
            reference: "MessEV Anlage 7 Nr. 6.3",
            wording: "Elektrizitätszähler in der Ausführung als Einphasen- und Mehrphasen-Wechselstromzähler mit elektronischem Messwerk für direkten Anschluss und Anschluss an Messwandler sowie eingebaute und getrennt angeordnete elektronische Zusatzeinrichtungen für Elektrizitätszähler, sofern diese netzbetrieben sind und bei batteriebetriebenen Geräten die Lebensdauer der Batterie mindestens für diesen Zeitraum ausreicht oder ein Batteriewechsel ohne Verletzung von Kennzeichen möglich ist mit Ausnahme der Einrichtungen nach Nummer 6.8",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::Gleichstromzaehler,
        Citation {
            reference: "MessEV Anlage 7 Nr. 6.4",
            wording: "Elektrizitätszähler für Gleichstrom mit Ausnahme der Elektrizitätszähler nach der Nummer 6.5",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::ElektronischerGleichstromzaehler,
        Citation {
            reference: "MessEV Anlage 7 Nr. 6.5",
            wording: "Elektrizitätszähler für Gleichstrom mit elektronischem Messwerk",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::Messwandler,
        Citation {
            reference: "MessEV Anlage 7 Nr. 6.6",
            wording: "Messwandler für Elektrizitätszähler",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::Ladeeinrichtung,
        Citation {
            reference: "MessEV Anlage 7 Nr. 6.7",
            wording: "Messgeräte und Zusatzeinrichtungen bei der Lieferung von Elektrizität für Elektrofahrzeuge und an Ladepunkten mit Ausnahme der Einrichtungen nach Nummer 6.8",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::SmartMeterGateway,
        Citation {
            reference: "MessEV Anlage 7 Nr. 6.8",
            wording: "Smart-Meter-Gateways, die den technischen Vorgaben des Teils 2 Kapitel 3 des Messstellenbetriebsgesetzes entsprechen sowie Kommunikationsadapter zur Anbindung von Messgeräten und Messeinrichtungen nach § 2 Satz 1 Nummer 10 des Messstellenbetriebsgesetzes an ein Smart-Meter-Gateway",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::Waermezaehler,
        Citation {
            reference: "MessEV Anlage 7 Nr. 7.1",
            wording: "Wärmezähler und Kältezähler",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::Heisswasserzaehler,
        Citation {
            reference: "MessEV Anlage 7 Nr. 7.2",
            wording: "Warm- und Heißwasserzähler für Wärmetauscher-Kreislaufsysteme",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::WaermeZusatzeinrichtung,
        Citation {
            reference: "MessEV Anlage 7 Nr. 7.3",
            wording: "elektronische Zusatzeinrichtungen für Wärme- und Kältezähler, sofern diese netzbetrieben sind und bei batteriebetriebenen Geräten die Lebensdauer der Batterie mindestens für diesen Zeitraum ausreicht oder ein Batteriewechsel ohne Verletzung von Kennzeichen möglich ist mit Ausnahme der Einrichtungen nach Nummer 6.8",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::Brennwertmessgeraet,
        Citation {
            reference: "MessEV Anlage 7 Nr. 10.1",
            wording: "Brennwertmessgeräte für Gase",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::BrennwertMengenumwerter,
        Citation {
            reference: "MessEV Anlage 7 Nr. 10.2",
            wording: "Brennwert-Mengenumwerter für Gase",
            source: ANLAGE_7_TEXT,
        },
    ),
    (
        Messgeraet::Gasdruckregelgeraet,
        Citation {
            reference: "MessEV Anlage 7 Nr. 10.3",
            wording: "Gasdruckregelgeräte zur thermischen Gasabrechnung, wenn Geräte der Genauigkeitsklassen AC 2,5 und AC 5 mindestens einmal jährlich und Geräte der Genauigkeitsklassen AC 10 mindestens in Zeitabständen, die der Eichfrist der zugehörigen Gaszähler entsprechen, vom Versorgungsunternehmen nachgeprüft, gekennzeichnet und die Ergebnisse aufgezeichnet werden",
            source: ANLAGE_7_TEXT,
        },
    ),
];

/// Every quote the rule can show.
pub fn all() -> Vec<Citation> {
    let mut all = vec![
        MESSEV_34_1_1,
        MESSEV_34_1_NR2,
        MESSEV_34_1_2,
        MESSEV_34_1_3,
        MESSEV_34_1_4,
        MESSEV_34_2_1,
        MESSEV_34_2_2,
        MESSEV_34_3_1,
        MESSEV_34_3_2,
        MESSEV_14,
        MESSEG_37_1_1_NR1,
        MESSEG_37_1_1_NR2,
        MESSEG_37_1_2,
        MESSEG_38_1,
        MESSEV_35_NR7,
        MESSEV_35_APPLICATION,
        GMVA_1_RESPECTIVE,
        GMVA_1_COORDINATION,
        GMVA_1_EXTENSION,
        GMVA_1_BESCHEID,
        GMVA_4,
        GMVA_7_2_1,
        GMVA_7_2_2,
        GMVA_7_2_4,
        GMVA_7_2_5,
        GMVA_ANNEX_2_T1,
        GMVA_ANNEX_2_T2,
        GMVA_ANNEX_3_LQ,
        GMVA_LOS_50,
        GMVA_ANNEX_7,
        MSBG_37_2,
        MSBG_25_1_1,
        TR_03109_4_3_2,
    ];
    all.extend(MESSEG_37_2);
    all.extend(GMVA_CATEGORY);
    all.extend(ANLAGE_7.iter().map(|(_, z)| *z));
    all
}

/// MsbG § 37 Abs. 2: the household is told at least three months before an iMSys.
pub const MSBG_37_2: Citation = Citation {
    reference: "MsbG § 37 Abs. 2",
    wording: "Spätestens drei Monate vor der Ausstattung der Messstelle mit einem intelligenten Messsystem nach § 29 Absatz 1 Nummer 1 und Absatz 2 oder mit einem intelligenten Messsystem und einer Steuerungseinrichtung nach § 29 Absatz 1 Nummer 2 hat der grundzuständige Messstellenbetreiber den betroffenen Anschlussnutzer, Anschlussnehmer, Anlagenbetreiber sowie Messstellenbetreiber zu informieren",
    source: MSBG_37,
};

/// MsbG § 25 Abs. 1 Satz 1: the gateway administrator keeps the gateway running.
pub const MSBG_25_1_1: Citation = Citation {
    reference: "MsbG § 25 Abs. 1 Satz 1",
    wording: "Der Smart-Meter-Gateway-Administrator muss einen zuverlässigen technischen Betrieb des intelligenten Messsystems und die Konfiguration der an das Smart-Meter-Gateway angeschlossenen technischen Einrichtungen einschließlich Steuerungseinrichtungen sowie diesbezügliche Zusatzleistungen nach § 34 Absatz 2 und 3 gewährleisten und organisatorisch sicherstellen und ist zu diesem Zweck für die Installation, Inbetriebnahme, Konfiguration, Administration, Überwachung und Wartung des Smart-Meter-Gateways und der informationstechnischen Anbindung von Messgeräten und von anderen an das Smart-Meter-Gateway angebundenen technischen Einrichtungen verantwortlich",
    source: MSBG_25,
};

/// TR-03109-4 § 3.2: every SM-PKI certificate has a period of validity.
pub const TR_03109_4_3_2: Citation = Citation {
    reference: "BSI TR-03109-4 Abschnitt 3.2",
    wording: "Jedes in der SM-PKI verwendete Zertifikat besitzt zudem eine Gültigkeitszeit und eine Verwendungszeit für den zugehörigen privaten Schlüssel, welche im Zertifikat angegeben werden.",
    source: TR_03109_4,
};

#[cfg(test)]
mod tests {
    use super::*;

    // every quote names a source the Regelwächter can fetch.
    #[test]
    fn every_citation_names_a_known_source() {
        for c in all() {
            let s = source(c.source).unwrap_or_else(|| panic!("{}: {}", c.reference, c.source));
            assert!(s.url.starts_with("https://"), "{}", s.id);
        }
        for s in SOURCES {
            assert!(all().iter().any(|c| c.source == s.id), "{} is cited by nothing", s.id);
        }
    }
}
