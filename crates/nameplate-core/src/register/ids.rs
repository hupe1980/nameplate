//! How a device and a place are named: FLAG code, serial, device number, DIN 43863-5
//! identification number, MeLo-ID or site key, external ids.

use std::fmt;
use std::str::FromStr;

use metering::ids::MeloId;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::Refusal;
use crate::rule::visible;

/// A manufacturer's FLAG code: three letters, upper case (DIN 43863-5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Flag([u8; 3]);

impl Flag {
    /// Parse a FLAG code, case-insensitive.
    pub fn parse(s: &str, field: &str) -> Result<Self, Refusal> {
        match s.as_bytes() {
            [a, b, c] if s.bytes().all(|b| b.is_ascii_alphabetic()) => {
                Ok(Self([a.to_ascii_uppercase(), b.to_ascii_uppercase(), c.to_ascii_uppercase()]))
            }
            _ => Err(Refusal::new(
                "flag-malformed",
                field,
                format!("„{}“ ist kein FLAG-Kürzel: erwartet sind drei Buchstaben wie EMH.", visible(s)),
            )),
        }
    }

    /// The code as text.
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap_or_default()
    }
}

impl fmt::Display for Flag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Check a short printable ASCII text (a serial, a device number): 1–`max` characters.
pub(crate) fn short_text(
    s: &str,
    max: usize,
    code: &'static str,
    field: &str,
    what: &str,
) -> Result<String, Refusal> {
    let t = s.trim();
    if t.is_empty() || t.len() > max || !t.bytes().all(|b| b.is_ascii_graphic() || b == b' ') {
        return Err(Refusal::new(
            code,
            field,
            format!("{what} „{}“: erwartet sind 1–{max} druckbare ASCII-Zeichen.", visible(s)),
        ));
    }
    Ok(t.to_owned())
}

/// Check a free text (a type designation, a source): 1–`max` characters, no control characters.
pub(crate) fn free_text(s: &str, max: usize, field: &str, what: &str) -> Result<String, Refusal> {
    let t = s.trim();
    let n = t.chars().count();
    if n == 0 || n > max || t.chars().any(char::is_control) {
        return Err(Refusal::new(
            "fact-malformed",
            field,
            format!("{what}: erwartet sind 1–{max} Zeichen ohne Steuerzeichen."),
        ));
    }
    Ok(t.to_owned())
}

/// A DIN 43863-5 identification number: medium, FLAG, production block, eight digits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DinNumber {
    /// The medium (`1` electricity, `6` heat, `7` gas, `8`/`9` water, …).
    pub medium: char,
    /// The manufacturer.
    pub flag: Flag,
    /// The production block, `00`–`FE`.
    pub block: u8,
    /// The eight-digit production number.
    pub number: u32,
}

impl DinNumber {
    /// Parse an identification number such as „1 EMH 00 12345678" (spaces ignored).
    pub fn parse(s: &str, field: &str) -> Result<Self, Refusal> {
        let malformed = || {
            Refusal::new(
                "identification-malformed",
                field,
                format!(
                    "„{}“ ist keine Identifikationsnummer nach DIN 43863-5: erwartet wie „1 EMH 00 12345678“.",
                    visible(s)
                ),
            )
        };
        let t: Vec<u8> = s.bytes().filter(|b| *b != b' ').collect();
        let [medium, f1, f2, f3, b1, b2, rest @ ..] = t.as_slice() else { return Err(malformed()) };
        let medium = char::from(medium.to_ascii_uppercase());
        if !matches!(medium, '1' | '4'..='9' | 'E' | 'F')
            || rest.len() != 8
            || !rest.iter().all(u8::is_ascii_digit)
        {
            return Err(malformed());
        }
        let flag = std::str::from_utf8(&[*f1, *f2, *f3])
            .ok()
            .and_then(|f| Flag::parse(f, field).ok())
            .ok_or_else(malformed)?;
        let block = std::str::from_utf8(&[*b1, *b2])
            .ok()
            .and_then(|h| u8::from_str_radix(h, 16).ok())
            .filter(|b| *b != 0xFF)
            .ok_or_else(malformed)?;
        let number = std::str::from_utf8(rest).ok().and_then(|n| n.parse().ok()).ok_or_else(malformed)?;
        Ok(Self { medium, flag, block, number })
    }
}

impl fmt::Display for DinNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}{:02X}{:08}", self.medium, self.flag, self.block, self.number)
    }
}

/// Where a device is installed: a market location or a site of the operator's own.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PlaceKey {
    /// A Messlokation by its MeLo-ID.
    Melo(MeloId),
    /// An operator's site key (water and heat meters often have no MeLo-ID).
    Site(String),
}

impl PlaceKey {
    /// Parse a key: a valid MeLo-ID, else a site key of 1–64 printable ASCII characters.
    pub fn parse(s: &str, field: &str) -> Result<Self, Refusal> {
        match MeloId::from_str(s) {
            Ok(m) => Ok(Self::Melo(m)),
            Err(_) => short_text(s, 64, "place-malformed", field, "Platz").map(Self::Site),
        }
    }
}

impl fmt::Display for PlaceKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Melo(m) => m.fmt(f),
            Self::Site(s) => f.write_str(s),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
enum PlaceJson {
    Melo(String),
    Site(String),
}

impl Serialize for PlaceKey {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Melo(m) => PlaceJson::Melo(m.to_string()),
            Self::Site(t) => PlaceJson::Site(t.clone()),
        }
        .serialize(s)
    }
}

impl<'de> Deserialize<'de> for PlaceKey {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        // The site key is checked in `Content::check`, which knows the field.
        Ok(match PlaceJson::deserialize(d)? {
            PlaceJson::Melo(m) => {
                Self::Melo(MeloId::from_str(&m).map_err(|_| serde::de::Error::custom(MARK_PLACE))?)
            }
            PlaceJson::Site(s) => Self::Site(s),
        })
    }
}

/// Error markers a `Deserialize` impl leaves for the decoder to turn into a code.
pub(crate) const MARK_PLACE: &str = "place-malformed";
pub(crate) const MARK_DATE: &str = "date-invalid";

/// The role a device has at a place; one device per (place, role) at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// The meter.
    Meter,
    /// The smart-meter gateway.
    Gateway,
    /// A current or voltage transformer.
    Transformer,
    /// An auxiliary device (a pulse adapter, a communication module).
    Auxiliary,
    /// A control device.
    Control,
}

impl Role {
    /// All roles.
    pub const ALL: [Self; 5] =
        [Self::Meter, Self::Gateway, Self::Transformer, Self::Auxiliary, Self::Control];

    /// The wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Meter => "meter",
            Self::Gateway => "gateway",
            Self::Transformer => "transformer",
            Self::Auxiliary => "auxiliary",
            Self::Control => "control",
        }
    }

    /// The role of a wire name.
    pub fn from_code(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.as_str() == s)
    }

    /// The German word.
    pub fn label(self) -> &'static str {
        match self {
            Self::Meter => "Zähler",
            Self::Gateway => "Smart-Meter-Gateway",
            Self::Transformer => "Wandler",
            Self::Auxiliary => "Zusatzeinrichtung",
            Self::Control => "Steuereinrichtung",
        }
    }
}

/// An id another system gives the device; unique per (owner, kind, id).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExternalId {
    /// The system that issued it („sap", „mdm").
    pub owner: String,
    /// What kind of id it is („equipment", „asset").
    pub kind: String,
    /// The id.
    pub id: String,
}

impl ExternalId {
    pub(crate) fn check(&mut self, field: &str) -> Result<(), Refusal> {
        for (value, name) in [(&mut self.owner, "owner"), (&mut self.kind, "kind"), (&mut self.id, "id")] {
            *value = short_text(value, 64, "fact-malformed", &format!("{field}.{name}"), "Externe Id")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn din_numbers() {
        let d = DinNumber::parse("1 emh 00 12345678", "din").unwrap();
        assert_eq!((d.medium, d.flag.as_str(), d.block, d.number), ('1', "EMH", 0, 12_345_678));
        assert_eq!(d.to_string(), "1EMH0012345678");
        // The production block is a byte in hex: block 10 is `0A`, and `10` is block 16.
        let d = DinNumber::parse("E TST 0a 12345678", "din").unwrap();
        assert_eq!((d.block, d.to_string().as_str()), (10, "ETST0A12345678"));
        assert_eq!(DinNumber::parse("ETST1012345678", "din").unwrap().block, 16);
        for bad in [
            "",
            "1EMH0012345",
            "2EMH0012345678",
            "1EM10012345678",
            "1EMHFF12345678",
            "1EMH0G12345678",
            "1EMH001234567X",
        ] {
            assert_eq!(DinNumber::parse(bad, "din").unwrap_err().code, "identification-malformed", "{bad}");
        }
    }

    #[test]
    fn places_and_flags() {
        assert!(matches!(PlaceKey::parse("DE00056266802AO6G56M11SN51G21M24S", "p"), Ok(PlaceKey::Melo(_))));
        assert_eq!(PlaceKey::parse("WS-0815", "p").unwrap(), PlaceKey::Site("WS-0815".into()));
        assert_eq!(PlaceKey::parse("", "p").unwrap_err().code, "place-malformed");
        assert_eq!(PlaceKey::parse("<b>\u{7}", "p").unwrap_err().code, "place-malformed");
        assert_eq!(Flag::parse("emh", "f").unwrap().as_str(), "EMH");
        assert_eq!(Flag::parse("EM1", "f").unwrap_err().code, "flag-malformed");
        assert_eq!(Flag::parse("ÄMH", "f").unwrap_err().code, "flag-malformed");
    }
}
