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

mod format;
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

use crate::parser::{Parsed, Source};
pub use crate::rule::PhoneRule;
pub use crate::types::PhoneType;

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
/// Two phones are equal when their E.164 forms are, however they were written. It displays and
/// serializes as E.164, and a database column holds it as E.164 text.
#[derive(Clone)]
pub struct Phone {
    number: PhoneNumber,
    country: Option<Id>,
}

impl Phone {
    /// Parses a number. A number with a `+` and its country code is read as written, and the
    /// countries don't change it. A national number, such as `06 12345678`, is read in each of
    /// `countries` in turn, and the first country it's valid in wins. A number dialed with a
    /// country's international prefix, such as `0031 6 12345678` from Belgium, reads as if it
    /// had a `+`, and keeps its own country. Surrounding spaces are ignored, and a `tel:` URI
    /// such as `tel:+31-20-123-4567;ext=12` reads too.
    ///
    /// Country codes are ISO 3166 letters in either case, such as `nl` or `US`. Codes the phone
    /// number data doesn't know are skipped.
    ///
    /// # Errors
    ///
    /// Fails with [`Error::NotANumber`] when the text isn't a number, with [`Error::NoCountry`]
    /// when a national number comes without countries, and with
    /// [`Error::Invalid`] when the number isn't valid, its calling code doesn't exist, or it
    /// belongs to another country than the ones given.
    pub fn parse(number: &str, countries: &[&str]) -> Result<Self, Error> {
        Self::read(number, countries, false)
    }

    /// Parses a number as [`parse`](Self::parse) does, but only checks that its length is
    /// possible in its country, not that it's in a range the country has handed out. Use it for
    /// numbers that newer ranges or unusual lines may hold. A country the number is valid in
    /// still wins over an earlier one where its length is only possible.
    ///
    /// # Errors
    ///
    /// Fails as [`parse`](Self::parse) does, when the length isn't possible.
    pub fn parse_lenient(number: &str, countries: &[&str]) -> Result<Self, Error> {
        Self::read(number, countries, true)
    }

    fn read(number: &str, countries: &[&str], lenient: bool) -> Result<Self, Error> {
        // A number with its `+` reads the same whatever the countries.
        match parser::parse(number, None) {
            Err(Error::NoCountry) => {}
            parsed => return Self::with_code(&parsed?, lenient),
        }

        let hints: Vec<&'static Metadata> = countries
            .iter()
            .filter_map(|code| country_id(code))
            .filter_map(|id| DATABASE.by_id(id.as_ref()))
            .collect();
        if hints.is_empty() {
            return Err(Error::NoCountry);
        }

        let mut possible = None;

        for hint in hints {
            let Ok(parsed) = parser::parse(number, Some(hint)) else {
                continue;
            };

            // Dialed abroad from the hint country, such as 0031 from Belgium: the number has its
            // own country, never the hint.
            if parsed.source == Source::Idd {
                if parser::valid_region(parsed.code, &parsed.national).is_some() {
                    return Self::with_code(&parsed, lenient);
                }
                if lenient && possible.is_none() {
                    possible = Self::with_code(&parsed, true).ok();
                }
                continue;
            }

            match parser::valid_region(parsed.code, &parsed.national) {
                // Valid, and valid in this country: +1 and +39 numbers belong to several.
                Some(metadata) if metadata.id() == hint.id() => {
                    return Self::new(&parsed, country_of(metadata));
                }
                // Lenient parsing settles for a possible length only when no country has the
                // number in a range it handed out, so a Dutch mobile stays Dutch with Germany
                // listed first. Its country is the one it reads back with.
                None if lenient && possible.is_none() && parser::is_possible(hint, &parsed.national) => {
                    possible = Self::possible(&parsed).ok();
                }
                // Invalid, or handed out by another country, such as a Canadian number read in
                // the US.
                _ => {}
            }
        }

        possible.ok_or(Error::Invalid)
    }

    /// A number with its calling code. An invalid number has no country of its own, so lenient
    /// parsing gives it the first country sharing its code whose numbers can have its length.
    fn with_code(parsed: &Parsed, lenient: bool) -> Result<Self, Error> {
        if let Some(metadata) = parser::valid_region(parsed.code, &parsed.national) {
            return Self::new(parsed, country_of(metadata));
        }
        if !lenient {
            return Err(Error::Invalid);
        }

        Self::possible(parsed)
    }

    /// A number as [`Deserialize`] reads it: E.164 digits as written, other text leniently.
    fn read_stored(text: &str) -> Result<Self, Error> {
        match text.strip_prefix('+') {
            Some(digits) if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) => {
                Self::with_code(&parser::parse_e164(digits)?, true)
            }
            _ => Self::parse_lenient(text, &[]),
        }
    }

    /// A number whose length is possible, in the country it reads back in.
    fn possible(parsed: &Parsed) -> Result<Self, Error> {
        let metadata = parser::possible_region(parsed.code, &parsed.national).ok_or(Error::Invalid)?;

        Self::new(parsed, country_of(metadata))
    }

    fn new(parsed: &Parsed, country: Option<Id>) -> Result<Self, Error> {
        Ok(Self {
            number: parser::phone_number(
                parsed.code,
                &parsed.national,
                parsed.extension.as_deref(),
                parsed.carrier.as_deref(),
            )?,
            country,
        })
    }

    /// The number in E.164, such as `+31612345678`. An extension is left out.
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

    /// The number as an RFC 3966 `tel:` URI, such as `tel:+31-6-12345678`, for links.
    #[must_use]
    pub fn rfc3966(&self) -> String {
        self.formatted(Mode::Rfc3966)
    }

    /// The number as someone in `country` dials it: national within the country, with the
    /// country's international prefix from elsewhere, such as `00 31 6 12345678` from Belgium
    /// or `011 31 6 12345678` from the US.
    ///
    /// # Errors
    ///
    /// Fails when `country` isn't a known country code.
    pub fn format_for_country(&self, country: &str) -> Result<String, Error> {
        format::for_country(self, known_country(country)?)
    }

    /// The number as a phone in `country` dials it, without spacing or extension, as
    /// libphonenumber's `formatNumberForMobileDialing` does: the national digits within the
    /// country, such as `0612345678`, and E.164 from elsewhere. North American numbers dial as
    /// E.164 within their own country too, and so do Mexican, Chilean and Uzbek fixed lines and
    /// mobiles.
    ///
    /// It's empty when the number can't be dialed from `country`: a number abroad that's only
    /// possible or can't be called from abroad, such as `+7 751 123 4567` from Kazakhstan, or a
    /// Brazilian fixed line or mobile within Brazil without the carrier code it needs.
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
        // An invalid number has no country of its own, so nothing says it can't be dialed.
        let dialable_from_abroad = !valid
            || self
                .country
                .and_then(|id| DATABASE.by_id(id.as_ref()))
                .is_none_or(|metadata| parser::is_dialable_from_abroad(metadata, &national));
        let format = |mode, carrier: Option<&str>| -> Result<String, Error> {
            let number = parser::phone_number(code, &national, None, carrier)?;
            Ok(number.format().mode(mode).to_string())
        };

        // Like libphonenumber, a country dials nationally the numbers of the main country for
        // the calling code, so a Vatican phone dials an Italian number nationally.
        let home = parser::main_metadata(code).is_some_and(|metadata| metadata.id() == from.as_ref());

        let formatted = if home {
            match from.as_ref() {
                // Brazilian fixed lines and mobiles need a carrier code within Brazil.
                "BR" if fixed_or_mobile => match self.number.carrier() {
                    Some(carrier) => format(Mode::National, Some(carrier.as_ref()))?,
                    None => String::new(),
                },
                _ if code == format::NANPA => {
                    let long_enough = DATABASE
                        .by_id(from.as_ref())
                        .is_some_and(|metadata| !parser::is_too_short(metadata, &national));
                    let mode = if dialable_from_abroad && long_enough {
                        Mode::E164
                    } else {
                        Mode::National
                    };
                    format(mode, None)?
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

    /// The country the number belongs to, as ISO 3166 letters such as `NL`. Non-geographic
    /// numbers, such as `+800` freephone numbers, have none.
    #[must_use]
    pub fn country(&self) -> Option<&str> {
        self.country.as_ref().map(AsRef::as_ref)
    }

    /// Whether the number belongs to one of `countries`, in either case.
    #[must_use]
    pub fn is_of_country(&self, countries: &[&str]) -> bool {
        self.country
            .is_some_and(|id| countries.iter().any(|code| country_id(code) == Some(id)))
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
        let national = self.number.national().to_string();
        let metadata = self
            .country
            .and_then(|id| DATABASE.by_id(id.as_ref()))
            .or_else(|| parser::region(self.calling_code(), &national));

        metadata.map_or(PhoneType::Unknown, |metadata| {
            parser::number_type(metadata, &national).into()
        })
    }

    /// Whether the number is of `kind`. Where a country's numbers don't tell mobile and fixed
    /// lines apart, as in the US, a [`PhoneType::FixedLineOrMobile`] number is both.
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

    /// Whether the number is only possible, not valid, and its length is possible in one of
    /// `countries` sharing its calling code. Its country is a guess then, as `+1 234 5678` may be
    /// American or Canadian.
    pub(crate) fn is_possible_in(&self, countries: &[&str]) -> bool {
        let national = self.number.national().to_string();

        parser::valid_region(self.calling_code(), &national).is_none()
            && countries
                .iter()
                .filter_map(|code| country_id(code))
                .filter_map(|id| DATABASE.by_id(id.as_ref()))
                .any(|metadata| {
                    metadata.country_code() == self.calling_code() && parser::is_possible(metadata, &national)
                })
    }

    fn formatted(&self, mode: Mode) -> String {
        self.number.format().mode(mode).to_string()
    }

    pub(crate) fn country_id(&self) -> Option<Id> {
        self.country
    }
}

/// The phone data's country for an ISO 3166 code in either case.
pub(crate) fn country_id(code: &str) -> Option<Id> {
    code.trim().to_ascii_uppercase().parse().ok()
}

fn known_country(code: &str) -> Result<Id, Error> {
    country_id(code).ok_or_else(|| Error::UnknownCountry(code.to_string()))
}

/// The country a number's phone data belongs to. The data for non-geographic numbers, such as
/// `+800`, has none.
fn country_of(metadata: &Metadata) -> Option<Id> {
    metadata.id().parse().ok()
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
        // phonenumber 0.3 compares how the code was written, so compare the E.164 forms.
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

/// Reads E.164 text, such as `+61012345678`, digit for digit: the calling code is split off and
/// the rest is the national number as written, never stripped of a national prefix again. The
/// number must be valid or, as with [`Phone::parse_lenient`], of a possible length, so every
/// phone that serializes reads back the same. Other text, such as `+31 6 12345678`, reads as
/// `parse_lenient` reads it. Validate input with [`Phone::parse`] or [`PhoneRule`] instead.
impl<'de> Deserialize<'de> for Phone {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let number = Cow::<str>::deserialize(deserializer)?;

        Phone::read_stored(&number).map_err(serde::de::Error::custom)
    }
}

/// Reads a column of E.164 text as [`Deserialize`] does, so every phone written reads back the
/// same. Text without a `+`, or of a length no number has, fails the read.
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
