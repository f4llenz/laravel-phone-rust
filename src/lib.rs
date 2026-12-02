//! Phone number validation, formatting and database columns, for
//! [Laravel for Rust](https://laravel.com/rust).
//!
//! A [`Phone`] is a number that parsed and is valid, so formatting it can't fail:
//!
//! ```
//! use laravel_phone::{Phone, PhoneType};
//!
//! let phone = Phone::parse("06 12345678", &["NL"])?;
//!
//! assert_eq!(phone.e164(), "+31612345678");
//! assert_eq!(phone.international(), "+31 6 12345678");
//! assert_eq!(phone.country(), Some("NL"));
//! assert_eq!(phone.number_type(), PhoneType::Mobile);
//! assert_eq!(phone.format_for_country("BE")?, "00 31 6 12345678");
//! # Ok::<(), laravel_phone::Error>(())
//! ```
//!
//! Validate a request field with [`PhoneRule`], and store a `Phone` in a column as E.164 text.

mod parser;
mod rule;
mod types;

// The README shows a database column, so its examples run with the `database` feature.
#[cfg(all(doctest, feature = "database"))]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

use std::borrow::Cow;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::str::FromStr;

#[cfg(feature = "database")]
use laravel::db::{AnyRow, Decode, Nullable, Value};
use phonenumber::country::Id;
use phonenumber::metadata::DATABASE;
use phonenumber::{Metadata, Mode, PhoneNumber};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::parser::Parsed;
pub use crate::rule::PhoneRule;
pub use crate::types::PhoneType;

/// The calling code the US, Canada and the Caribbean share.
const NANPA: u16 = 1;

/// Why a number isn't a [`Phone`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The text isn't a phone number at all.
    NotANumber,
    /// The number has no `+` and no country was given to read it in.
    NoCountry,
    /// The number parsed, but isn't a valid number in any of the countries.
    Invalid,
    /// The country code isn't one the phone number data knows, such as `UK` instead of `GB`.
    UnknownCountry(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotANumber => f.write_str("the text isn't a phone number"),
            Self::NoCountry => f.write_str("the number has no country code and no country was given"),
            Self::Invalid => f.write_str("the number isn't valid in the given countries"),
            Self::UnknownCountry(code) => write!(f, "`{code}` isn't a known country code"),
        }
    }
}

impl std::error::Error for Error {}

/// A valid phone number.
///
/// Two phones are equal when their E.164 forms are. It displays, serializes and is stored as E.164.
#[derive(Clone)]
pub struct Phone {
    number: PhoneNumber,
    country: Option<Id>,
}

impl Phone {
    /// Parses a number. A number with a `+` and its country code reads as written. A national
    /// number reads in each of `countries` in turn, and the first country it's valid in wins.
    /// Country codes are ISO 3166 letters in either case; unknown codes are skipped.
    ///
    /// # Errors
    ///
    /// Fails with [`Error::NotANumber`] when the text isn't a number, with [`Error::NoCountry`]
    /// when a national number comes without countries, and with [`Error::Invalid`] otherwise.
    pub fn parse(number: &str, countries: &[&str]) -> Result<Self, Error> {
        Self::read(number, countries, false)
    }

    /// Parses a number as [`parse`](Self::parse) does, but only checks that its length is
    /// possible. A country the number is valid in still wins.
    ///
    /// # Errors
    ///
    /// Fails as [`parse`](Self::parse) does, when the length isn't possible.
    pub fn parse_lenient(number: &str, countries: &[&str]) -> Result<Self, Error> {
        Self::read(number, countries, true)
    }

    fn read(number: &str, countries: &[&str], lenient: bool) -> Result<Self, Error> {
        match parser::parse(number, None) {
            Err(Error::NoCountry) => {}
            parsed => return Self::with_code(&parsed?, lenient),
        }

        let hints: Vec<_> = countries.iter().filter_map(|code| metadata(code)).collect();
        if hints.is_empty() {
            return Err(Error::NoCountry);
        }

        let mut possible = None;

        for hint in hints {
            let Ok(parsed) = parser::parse(number, Some(hint)) else {
                continue;
            };

            // A number dialed abroad, such as 0031 from Belgium, keeps its own country. A national
            // number must be valid in the hint: +1 and +39 belong to several countries.
            match parser::valid_region(parsed.code, &parsed.national) {
                Some(metadata) if parsed.idd || metadata.id() == hint.id() => return Self::new(&parsed, metadata),
                None if lenient
                    && possible.is_none()
                    && (parsed.idd || parser::is_possible(hint, &parsed.national)) =>
                {
                    possible = Self::with_code(&parsed, true).ok();
                }
                _ => {}
            }
        }

        possible.ok_or(Error::Invalid)
    }

    /// A number with its calling code. Leniently, a number that's only possible takes the first
    /// country sharing its code whose numbers can have its length, so it reads back the same.
    fn with_code(parsed: &Parsed, lenient: bool) -> Result<Self, Error> {
        match parser::valid_region(parsed.code, &parsed.national) {
            Some(metadata) => Self::new(parsed, metadata),
            None if lenient => Self::new(
                parsed,
                parser::possible_region(parsed.code, &parsed.national).ok_or(Error::Invalid)?,
            ),
            None => Err(Error::Invalid),
        }
    }

    /// E.164 digits as written, other text leniently.
    fn read_stored(text: &str) -> Result<Self, Error> {
        match text.strip_prefix('+') {
            Some(digits) if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) => {
                Self::with_code(&parser::parse_e164(digits)?, true)
            }
            _ => Self::parse_lenient(text, &[]),
        }
    }

    fn new(parsed: &Parsed, metadata: &'static Metadata) -> Result<Self, Error> {
        Ok(Self {
            number: parser::phone_number(
                parsed.code,
                &parsed.national,
                parsed.extension.as_deref(),
                parsed.carrier.as_deref(),
            )?,
            country: metadata.id().parse().ok(),
        })
    }

    /// The number in E.164, such as `+31612345678`, without the extension.
    #[must_use]
    pub fn e164(&self) -> String {
        self.formatted(Mode::E164)
    }

    /// The number as the world dials it, such as `+31 6 12345678`.
    #[must_use]
    pub fn international(&self) -> String {
        self.formatted(Mode::International)
    }

    /// The number as its own country dials it, such as `06 12345678`.
    #[must_use]
    pub fn national(&self) -> String {
        self.formatted(Mode::National)
    }

    /// The number as an RFC 3966 `tel:` URI, such as `tel:+31-6-12345678`.
    #[must_use]
    pub fn rfc3966(&self) -> String {
        self.formatted(Mode::Rfc3966)
    }

    /// The number as someone in `country` dials it, such as `00 31 6 12345678` from Belgium.
    ///
    /// # Errors
    ///
    /// Fails when `country` isn't a known country code.
    pub fn format_for_country(&self, country: &str) -> Result<String, Error> {
        let from = known_country(country)?;
        let code = self.calling_code();

        // Within North America a call dials the 1, and countries sharing a calling code, such as
        // the UK and Jersey, dial each other nationally.
        if code == NANPA && from.country_code() == NANPA {
            return Ok(format!("{NANPA} {}", self.national()));
        }
        if code == from.country_code() || self.country() == Some(from.id()) {
            return Ok(self.national());
        }

        let international = self.international();
        let prefix = from.preferred_international_prefix().or_else(|| {
            let pattern = from.international_prefix()?.as_str();
            pattern.bytes().all(|byte| byte.is_ascii_digit()).then_some(pattern)
        });

        Ok(match prefix {
            Some(prefix) => format!("{prefix} {}", international.trim_start_matches('+')),
            None => international,
        })
    }

    /// The number as a phone in `country` dials it, as libphonenumber's
    /// `formatNumberForMobileDialing` does: national digits at home and E.164 from elsewhere,
    /// without the extension. It's empty when `country` can't dial the number.
    ///
    /// # Errors
    ///
    /// Fails when `country` isn't a known country code.
    pub fn format_for_mobile_dialing(&self, country: &str) -> Result<String, Error> {
        let from = known_country(country)?;
        let code = self.calling_code();
        let national = self.number.national().to_string();
        let kind = self.number_type();
        let valid = kind != PhoneType::Unknown;
        let fixed_or_mobile = matches!(
            kind,
            PhoneType::FixedLine | PhoneType::Mobile | PhoneType::FixedLineOrMobile
        );
        let dialable_from_abroad = !valid
            || self
                .data()
                .is_none_or(|metadata| parser::is_dialable_from_abroad(metadata, &national));
        let format = |mode, carrier: Option<&str>| -> Result<String, Error> {
            Ok(parser::phone_number(code, &national, None, carrier)?
                .format()
                .mode(mode)
                .to_string())
        };

        // The main country for the calling code dials its numbers nationally, so a Vatican
        // phone dials an Italian number nationally.
        let home = parser::main_metadata(code).is_some_and(|main| main.id() == from.id());

        let formatted = if home {
            match from.id() {
                "BR" if fixed_or_mobile => match self.number.carrier() {
                    Some(carrier) => format(Mode::National, Some(carrier.as_ref()))?,
                    None => String::new(),
                },
                _ if code == NANPA => {
                    if dialable_from_abroad && !parser::is_too_short(from, &national) {
                        format(Mode::E164, None)?
                    } else {
                        format(Mode::National, None)?
                    }
                }
                "MX" | "CL" | "UZ" if fixed_or_mobile && dialable_from_abroad => format(Mode::E164, None)?,
                _ => format(Mode::National, None)?,
            }
        } else if valid && dialable_from_abroad {
            self.e164()
        } else {
            String::new()
        };

        Ok(formatted
            .chars()
            .filter(|c| c.is_ascii_digit() || matches!(c, '+' | '*' | '#'))
            .collect())
    }

    /// The country, as ISO 3166 letters such as `NL`. Non-geographic numbers, such as `+800`
    /// freephone numbers, have none.
    #[must_use]
    pub fn country(&self) -> Option<&str> {
        self.country.as_ref().map(AsRef::as_ref)
    }

    /// Whether the number belongs to one of `countries`, in either case.
    #[must_use]
    pub fn is_of_country(&self, countries: &[&str]) -> bool {
        self.country().is_some_and(|country| {
            countries
                .iter()
                .any(|code| metadata(code).is_some_and(|metadata| metadata.id() == country))
        })
    }

    /// The country calling code, such as `31` for the Netherlands.
    #[must_use]
    pub fn calling_code(&self) -> u16 {
        self.number.code().value()
    }

    /// The extension, such as `12` for `+31 6 12345678 ext. 12`.
    #[must_use]
    pub fn extension(&self) -> Option<&str> {
        self.number.extension().map(AsRef::as_ref)
    }

    /// The kind of line, such as [`PhoneType::Mobile`].
    #[must_use]
    pub fn number_type(&self) -> PhoneType {
        self.data().map_or(PhoneType::Unknown, |metadata| {
            parser::number_type(metadata, &self.number.national().to_string()).into()
        })
    }

    /// Whether the number is of `kind`. A [`PhoneType::FixedLineOrMobile`] number is both.
    #[must_use]
    pub fn is_type(&self, kind: PhoneType) -> bool {
        let actual = self.number_type();

        actual == kind
            || (actual == PhoneType::FixedLineOrMobile && matches!(kind, PhoneType::Mobile | PhoneType::FixedLine))
    }

    /// Whether the number is a mobile number, or one that may be.
    #[must_use]
    pub fn is_mobile(&self) -> bool {
        self.is_type(PhoneType::Mobile)
    }

    /// Whether the number is only possible and its length is possible in one of `countries`
    /// sharing its calling code, so its country is a guess.
    pub(crate) fn is_possible_in(&self, countries: &[&str]) -> bool {
        let national = self.number.national().to_string();

        parser::valid_region(self.calling_code(), &national).is_none()
            && countries.iter().filter_map(|code| metadata(code)).any(|metadata| {
                metadata.country_code() == self.calling_code() && parser::is_possible(metadata, &national)
            })
    }

    /// The phone data of the number's country, or of its calling code when it has none.
    fn data(&self) -> Option<&'static Metadata> {
        self.country.map_or_else(
            || parser::main_metadata(self.calling_code()),
            |id| DATABASE.by_id(id.as_ref()),
        )
    }

    fn formatted(&self, mode: Mode) -> String {
        self.number.format().mode(mode).to_string()
    }
}

/// The phone data for an ISO 3166 code in either case.
pub(crate) fn metadata(code: &str) -> Option<&'static Metadata> {
    let id: Id = code.trim().to_ascii_uppercase().parse().ok()?;

    DATABASE.by_id(id.as_ref())
}

fn known_country(code: &str) -> Result<&'static Metadata, Error> {
    metadata(code).ok_or_else(|| Error::UnknownCountry(code.to_string()))
}

impl FromStr for Phone {
    type Err = Error;

    /// Parses a number with its country code, such as `+31 6 12345678`.
    fn from_str(number: &str) -> Result<Self, Error> {
        Self::parse(number, &[])
    }
}

impl fmt::Display for Phone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.e164())
    }
}

impl fmt::Debug for Phone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Phone({})", self.e164())
    }
}

impl PartialEq for Phone {
    fn eq(&self, other: &Self) -> bool {
        self.e164() == other.e164()
    }
}

impl Eq for Phone {}

impl Hash for Phone {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.e164().hash(state);
    }
}

impl Serialize for Phone {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.e164())
    }
}

/// Reads E.164 text digit for digit, so every phone that serializes reads back the same. Only
/// the length is checked, as [`Phone::parse_lenient`] does, so validate input with
/// [`Phone::parse`] or [`PhoneRule`] instead.
impl<'de> Deserialize<'de> for Phone {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let number = Cow::<str>::deserialize(deserializer)?;

        Phone::read_stored(&number).map_err(serde::de::Error::custom)
    }
}

/// Reads a column of E.164 text as [`Deserialize`] does.
#[cfg(feature = "database")]
impl Decode for Phone {
    fn decode(row: &AnyRow, index: usize) -> laravel::Result<Self> {
        Ok(Phone::read_stored(&String::decode(row, index)?)?)
    }
}

#[cfg(feature = "database")]
impl From<Phone> for Value<'_> {
    fn from(phone: Phone) -> Self {
        Value::Text(Some(Cow::Owned(phone.e164())))
    }
}

#[cfg(feature = "database")]
impl<'a> From<&'a Phone> for Value<'a> {
    fn from(phone: &'a Phone) -> Self {
        Value::Text(Some(Cow::Owned(phone.e164())))
    }
}

#[cfg(feature = "database")]
impl<'a> From<&&'a Phone> for Value<'a> {
    fn from(phone: &&'a Phone) -> Self {
        (*phone).into()
    }
}

#[cfg(feature = "database")]
impl Nullable for Phone {
    fn null() -> Value<'static> {
        Value::Text(None)
    }
}
