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
use phonenumber::{Mode, PhoneNumber};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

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
    /// `countries` in turn, and the first country it's valid in wins.
    ///
    /// Country codes are ISO 3166 letters in either case, such as `nl` or `US`. Codes the phone
    /// number data doesn't know are skipped.
    ///
    /// # Errors
    ///
    /// Fails when the text isn't a number, when a national number comes without countries, or
    /// when the number isn't valid.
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
        if !phonenumber::is_viable(number) {
            return Err(Error::NotANumber);
        }

        // A number with its country code is read without a country: phonenumber 0.3 strips the
        // given country's national prefix from it otherwise.
        if let Ok(parsed) = phonenumber::parse(None, number) {
            let (accepted, country) = if lenient {
                // An invalid number has no country of its own, so it takes its code's main one.
                let country = parsed
                    .country()
                    .id()
                    .or_else(|| main_metadata(&parsed).and_then(|metadata| metadata.id().parse().ok()));
                (is_possible(&parsed, country), country)
            } else {
                (parsed.is_valid(), parsed.country().id())
            };

            return accepted
                .then_some(Self {
                    number: parsed,
                    country,
                })
                .ok_or(Error::Invalid);
        }

        let mut tried = false;
        let mut possible = None;

        for id in countries.iter().filter_map(|code| country_id(code)) {
            let Ok(parsed) = phonenumber::parse(Some(id), number) else {
                continue;
            };
            tried = true;

            // Valid, and valid in this country: +1 and +44 numbers belong to several.
            if parsed.is_valid() && parsed.country().id() == Some(id) {
                return Ok(Self {
                    number: parsed,
                    country: Some(id),
                });
            }

            // Lenient parsing settles for a possible length only when no country has the number
            // in a range it handed out, so a Dutch mobile stays Dutch with Germany listed first.
            if lenient && possible.is_none() && is_possible(&parsed, Some(id)) {
                possible = Some(Self {
                    number: parsed,
                    country: Some(id),
                });
            }
        }

        possible.ok_or(if tried { Error::Invalid } else { Error::NoCountry })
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

    /// The number as a phone in `country` dials it, without spacing: the national digits within
    /// the country, such as `0612345678`, and E.164 from elsewhere.
    ///
    /// # Errors
    ///
    /// Fails when `country` isn't a known country code.
    pub fn format_for_mobile_dialing(&self, country: &str) -> Result<String, Error> {
        let country = known_country(country)?;

        Ok(if self.country == Some(country) {
            self.national().chars().filter(char::is_ascii_digit).collect()
        } else {
            self.e164()
        })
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
        self.number.number_type(&DATABASE).into()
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

/// The phone data of the main country for the number's calling code, such as Australia's for +61.
fn main_metadata(number: &PhoneNumber) -> Option<&'static phonenumber::Metadata> {
    DATABASE.by_code(&number.code().value()).and_then(|all| {
        all.iter()
            .find(|metadata| metadata.is_main_country_for_code())
            .or(all.first())
            .copied()
    })
}

/// Whether the number's length is one its country's numbers can have. The phone data leaves the
/// general lengths empty, so they're the lengths of every kind of number, local ones included.
fn is_possible(number: &PhoneNumber, country: Option<Id>) -> bool {
    use phonenumber::Type;

    // An invalid number has no metadata of its own when its calling code is shared, as +61 is by
    // Australia and its islands, so read the given country's, or the code's main country's.
    let metadata = country
        .and_then(|id| DATABASE.by_id(id.as_ref()))
        .or_else(|| main_metadata(number));
    let Some(metadata) = metadata else {
        return false;
    };
    let national = number.national();
    let digits = national.value().to_string().len() + usize::from(national.zeros());
    let Ok(length) = u16::try_from(digits) else {
        return false;
    };
    let kinds = [
        Type::FixedLine,
        Type::Mobile,
        Type::TollFree,
        Type::PremiumRate,
        Type::SharedCost,
        Type::PersonalNumber,
        Type::Voip,
        Type::Pager,
        Type::Uan,
        Type::Voicemail,
    ];

    kinds
        .into_iter()
        .filter_map(|kind| metadata.descriptors().get(kind))
        .any(|descriptor| {
            descriptor.possible_length().contains(&length) || descriptor.possible_local_length().contains(&length)
        })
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

impl<'de> Deserialize<'de> for Phone {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let number = Cow::<str>::deserialize(deserializer)?;

        number.parse().map_err(serde::de::Error::custom)
    }
}

/// Reads a column of E.164 text. A number that no longer parses, such as after a country
/// renumbered, fails the read.
#[cfg(feature = "database")]
impl Decode for Phone {
    fn decode(row: &AnyRow, index: usize) -> laravel::Result<Self> {
        Ok(String::decode(row, index)?.parse()?)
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
