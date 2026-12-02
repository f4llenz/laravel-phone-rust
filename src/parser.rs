//! Reading a number and its country as libphonenumber does. phonenumber 0.3 strips national
//! prefixes off valid numbers and drops significant leading zeros, so this reads the digits and
//! hands phonenumber a number it only has to format.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

use phonenumber::metadata::{DATABASE, Descriptor};
use phonenumber::{Metadata, NationalNumber, PhoneNumber, Type};
use regex::{Captures, Regex, RegexBuilder};

use crate::Error;

/// A number split into its calling code and national significant number, leading zeros kept.
pub(crate) struct Parsed {
    pub(crate) code: u16,
    pub(crate) national: String,
    pub(crate) extension: Option<String>,
    pub(crate) carrier: Option<String>,
    /// Dialed with the hint country's international prefix, such as `00`.
    pub(crate) idd: bool,
}

const MIN_NATIONAL: usize = 2;
const MAX_NATIONAL: usize = 17;
const MAX_INPUT: usize = 250;

const SPACES: &str = r" \u{A0}\t";
const EXTENSION_PUNCTUATION: &str = r"[:\.\u{FF0E}]?";

/// libphonenumber's extension patterns, at the end of the number.
static EXTENSION: LazyLock<Regex> = LazyLock::new(|| {
    let digits = |max: u8| format!(r"(\p{{Nd}}{{1,{max}}})");
    let explicit = format!(
        r"[{SPACES},]*(?:e?xt(?:ensi(?:o\u{{301}}?|ó))?n?|ｅ?ｘｔｎ?|доб|anexo){EXTENSION_PUNCTUATION}[{SPACES},-]*{}#?",
        digits(20)
    );
    let ambiguous = format!(
        r"[{SPACES},]*(?:[xｘ#＃~～]|int|ｉｎｔ){EXTENSION_PUNCTUATION}[{SPACES},-]*{}#?",
        digits(9)
    );
    let american = format!(r"[- ]+{}#", digits(6));
    let auto_dialling = format!(
        r"[{SPACES}]*(?:,{{2}}|;){EXTENSION_PUNCTUATION}[{SPACES},-]*{}#?",
        digits(15)
    );
    let only_commas = format!(r"[{SPACES}]*,+{EXTENSION_PUNCTUATION}[{SPACES},-]*{}#?", digits(9));
    let rfc = format!(";ext={}", digits(20));

    Regex::new(&format!(
        "(?i)(?:{rfc}|{explicit}|{ambiguous}|{american}|{auto_dialling}|{only_commas})$"
    ))
    .expect("the extension pattern compiles")
});

/// libphonenumber's punctuation between digits, without the `x`, which an extension reads.
const PUNCTUATION: &str = r"\-\u{2010}-\u{2015}\u{2212}\u{30FC}\u{FF0D}-\u{FF0F} \u{A0}\u{AD}\u{200B}\u{2060}\u{3000}()\u{FF08}\u{FF09}\u{FF3B}\u{FF3D}.\[\]/~\u{2053}\u{223C}\u{FF5E}";

/// libphonenumber's `VALID_PHONE_NUMBER`: two digits alone, or at least three with punctuation
/// and an optional `+`, and letters for a vanity number such as `FLOWERS`.
static WRITTEN_NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"^(?:\d{{2}}|[+＋]?(?:[{PUNCTUATION}]*\d){{3,}}[{PUNCTUATION}\da-zA-Z]*)$"
    ))
    .expect("the pattern compiles")
});

/// Reads `text`, with `hint` as the country a number without a `+` is dialed from.
pub(crate) fn parse(text: &str, hint: Option<&'static Metadata>) -> Result<Parsed, Error> {
    if text.chars().count() > MAX_INPUT {
        return Err(Error::NotANumber);
    }

    let text = from_tel_uri(&ascii_digits(text.trim()))?;
    let number = extract(&text).ok_or(Error::NotANumber)?;
    let (number, extension) = strip_extension(number);

    if !phonenumber::is_viable(number) {
        return Err(Error::NotANumber);
    }

    let digits = normalize(number);
    let (digits, idd) = if number.starts_with(['+', '＋']) {
        (digits.as_str(), false)
    } else {
        let hint = hint.ok_or(Error::NoCountry)?;
        let Some(rest) = strip_international_prefix(&digits, hint) else {
            let code = hint.country_code();
            return match code_without_plus(&digits, hint) {
                Some((national, carrier)) => {
                    let mut parsed = finish(code, &national, extension, None)?;
                    parsed.carrier = parsed.carrier.or(carrier);
                    Ok(parsed)
                }
                None => finish(code, &digits, extension, Some(hint)),
            };
        };
        (rest, true)
    };

    let (code, national) = split_calling_code(digits).ok_or(Error::Invalid)?;
    let mut parsed = finish(code, national, extension, None)?;
    parsed.idd = idd;

    Ok(parsed)
}

/// Whether the whole of `text` is a number, with nothing around it.
pub(crate) fn is_written_as_number(text: &str) -> bool {
    if text.chars().count() > MAX_INPUT {
        return false;
    }
    let Ok(text) = from_tel_uri(&ascii_digits(text.trim())) else {
        return false;
    };
    let (number, _) = strip_extension(&text);
    let letters = number.chars().filter(char::is_ascii_alphabetic).count();

    // Fewer than three letters aren't read as digits, so they'd be text the parser drops.
    WRITTEN_NUMBER.is_match(number) && (letters == 0 || letters >= 3)
}

/// E.164 digits without the `+`, split into the calling code and the national number as written.
pub(crate) fn parse_e164(digits: &str) -> Result<Parsed, Error> {
    let (code, national) = split_calling_code(digits).ok_or(Error::Invalid)?;

    if !(MIN_NATIONAL..=MAX_NATIONAL).contains(&national.len()) {
        return Err(Error::Invalid);
    }

    Ok(Parsed {
        code,
        national: national.to_string(),
        extension: None,
        carrier: None,
        idd: false,
    })
}

/// Strips the national prefix of the hint, or of the calling code's main country, where what's
/// left is still a whole number, and checks the length.
fn finish(code: u16, digits: &str, extension: Option<String>, hint: Option<&Metadata>) -> Result<Parsed, Error> {
    let mut digits = digits.to_string();
    if digits.len() < MIN_NATIONAL {
        return Err(Error::Invalid);
    }

    let mut carrier = None;
    if let Some(metadata) = hint.or_else(|| main_metadata(code)) {
        let (stripped, code) = strip_national_prefix(&digits, metadata);
        if !matches!(
            length(metadata, stripped.len()),
            Length::TooShort | Length::LocalOnly | Length::Invalid
        ) {
            digits = stripped;
            carrier = code.filter(|code| !code.is_empty());
        }
    }

    if !(MIN_NATIONAL..=MAX_NATIONAL).contains(&digits.len()) {
        return Err(Error::Invalid);
    }

    Ok(Parsed {
        code,
        national: digits,
        extension,
        carrier,
        idd: false,
    })
}

/// A `tel:` URI as a plain number, with a `+` phone context in front and the extension kept.
/// Parameters must follow RFC 3966, and `phone-context`, `ext` and `isub` may each come once.
fn from_tel_uri(text: &str) -> Result<String, Error> {
    let lower = text.to_ascii_lowercase();
    let start = if lower.starts_with("tel:") {
        4
    } else if lower.contains(";phone-context=") {
        0
    } else {
        return Ok(text.to_string());
    };

    let mut parts = text[start..].split(';');
    let number = parts.next().unwrap_or_default();
    if !number.chars().any(|c| c.is_ascii_digit()) {
        return Err(Error::NotANumber);
    }
    let (mut context, mut extension, mut subaddress) = (None, None, None);

    for parameter in parts {
        let (name, value) = match parameter.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (parameter, None),
        };
        let matches = |pattern: &str| value.is_some_and(|value| cached(pattern).is_match(value));
        if !cached(r"^[a-zA-Z\d-]+$").is_match(name) {
            return Err(Error::NotANumber);
        }

        let (slot, valid) = match name.to_ascii_lowercase().as_str() {
            // A global number, such as `+31`, or a domain name.
            "phone-context" => (
                &mut context,
                matches(r"^\+[\d\-.()]*\d[\d\-.()]*$")
                    || matches(r"^(?:[a-zA-Z\d]+(?:-*[a-zA-Z\d])*\.)*[a-zA-Z]+(?:-*[a-zA-Z\d])*\.?$"),
            ),
            "ext" => (&mut extension, matches(r"^[\d\-.()]*\d[\d\-.()]*$")),
            "isub" => (
                &mut subaddress,
                matches(r"^(?:[a-zA-Z\d\-_.!~*'()/?:@&=+$,]|%[\da-fA-F]{2})+$"),
            ),
            _ if value.is_none() || matches(r"^(?:[a-zA-Z\d\-_.!~*'()\[\]/:&+$]|%[\da-fA-F]{2})+$") => continue,
            _ => return Err(Error::NotANumber),
        };

        if !valid || slot.replace(value.unwrap_or_default()).is_some() {
            return Err(Error::NotANumber);
        }
    }

    // A domain only says where the number is local, so the number reads in the given country.
    let mut uri = context
        .filter(|context| context.starts_with('+'))
        .unwrap_or_default()
        .to_string();
    uri.push_str(number);
    if let Some(extension) = extension {
        uri.push_str(";ext=");
        uri.extend(extension.chars().filter(char::is_ascii_digit));
    }

    Ok(uri)
}

/// The number in `text`: from the first `+` or digit to the last letter, digit or `#`, and
/// before a second number.
fn extract(text: &str) -> Option<&str> {
    let start = text.find(|c: char| matches!(c, '+' | '＋') || decimal(c).is_some())?;
    let number = text[start..].trim_end_matches(|c: char| !(c.is_alphanumeric() || c == '#'));
    let second = number
        .char_indices()
        .find(|&(index, c)| matches!(c, '\\' | '/') && number[index + 1..].trim_start_matches(' ').starts_with('x'));

    Some(second.map_or(number, |(index, _)| &number[..index])).filter(|number| !number.is_empty())
}

fn strip_extension(number: &str) -> (&str, Option<String>) {
    let Some(captures) = EXTENSION.captures(number) else {
        return (number, None);
    };
    let start = captures.get(0).map_or(number.len(), |found| found.start());

    if !phonenumber::is_viable(&number[..start]) {
        return (number, None);
    }

    let extension = captures
        .iter()
        .skip(1)
        .flatten()
        .next()
        .map(|found| normalize(found.as_str()));

    (&number[..start], extension)
}

/// The digits after the hint's international prefix, such as `00`. A calling code can't start
/// with 0, so a prefix followed by one isn't stripped.
fn strip_international_prefix<'a>(digits: &'a str, hint: &Metadata) -> Option<&'a str> {
    let found = looking_at(hint.international_prefix()?.as_str()).find(digits)?;

    Some(&digits[found.end()..]).filter(|rest| !rest.starts_with('0'))
}

/// The calling code at the start of the digits, and the rest.
fn split_calling_code(digits: &str) -> Option<(u16, &str)> {
    if digits.starts_with('0') {
        return None;
    }

    (1..=3.min(digits.len())).find_map(|length| {
        let code = digits[..length].parse().ok()?;
        DATABASE.region(&code).map(|_| (code, &digits[length..]))
    })
}

/// The national number and carrier code when the digits start with the hint's calling code
/// without a `+`, such as `31 6 12345678` in the Netherlands, unless they're whole as written,
/// as Rwanda's `250 123 456` is.
fn code_without_plus(digits: &str, hint: &Metadata) -> Option<(String, Option<String>)> {
    let rest = digits.strip_prefix(&hint.country_code().to_string())?;
    let (national, carrier) = strip_national_prefix(rest, hint);
    let general = hint.descriptors().general();

    ((!matches_pattern(general, digits) && matches_pattern(general, &national))
        || length(hint, digits.len()) == Length::TooLong)
        .then(|| (national, carrier.filter(|code| !code.is_empty())))
}

/// Strips a national prefix, such as the 0 of `06 12345678`, and returns the carrier code it
/// held. libphonenumber's `maybeStripNationalPrefixAndCarrierCode`.
fn strip_national_prefix(digits: &str, metadata: &Metadata) -> (String, Option<String>) {
    // Without a pattern of its own, the national prefix is the pattern.
    let pattern = match (metadata.national_prefix_for_parsing(), metadata.national_prefix()) {
        (Some(pattern), _) => pattern.as_str().to_string(),
        (None, Some(prefix)) => regex::escape(prefix),
        (None, None) => return (digits.to_string(), None),
    };
    let Some(captures) = looking_at(&pattern).captures(digits) else {
        return (digits.to_string(), None);
    };
    let general = metadata.descriptors().general();
    let viable = matches_pattern(general, digits);
    let end = captures.get(0).map_or(0, |found| found.end());

    let first_group = || captures.get(1).map(|found| found.as_str().to_string());

    let (national, carrier) = match metadata.national_prefix_transform_rule() {
        Some(rule) if captures.len() > 1 && captures.get(captures.len() - 1).is_some() => (
            format!("{}{}", expand(rule, &captures), &digits[end..]),
            first_group().filter(|_| captures.len() > 2),
        ),
        _ => (digits[end..].to_string(), first_group()),
    };

    if viable && !matches_pattern(general, &national) {
        (digits.to_string(), None)
    } else {
        (national, carrier)
    }
}

/// A transform rule such as `9$1`, with Java's `$1` read as Rust's `${1}`.
fn expand(rule: &str, captures: &Captures<'_>) -> String {
    let mut expanded = String::new();
    let mut chars = rule.chars().peekable();

    while let Some(c) = chars.next() {
        match chars.peek().and_then(|next| next.to_digit(10)).filter(|_| c == '$') {
            Some(group) => {
                chars.next();
                expanded.push_str(captures.get(group as usize).map_or("", |found| found.as_str()));
            }
            None => expanded.push(c),
        }
    }

    expanded
}

/// The country that handed the number out, such as Italy or the Vatican for +39 06 698 12345.
/// libphonenumber's `getRegionCodeForNumber`, for valid numbers.
pub(crate) fn valid_region(code: u16, national: &str) -> Option<&'static Metadata> {
    let all = DATABASE.by_code(&code)?;
    let region = if all.len() == 1 {
        all[0]
    } else {
        all.into_iter().find(|metadata| match metadata.leading_digits() {
            Some(pattern) => looking_at(pattern.as_str()).is_match(national),
            None => number_type(metadata, national) != Type::Unknown,
        })?
    };

    (number_type(region, national) != Type::Unknown).then_some(region)
}

/// The first country sharing the calling code, the main one first, whose numbers can have the
/// length. It depends on the number alone, so a number reads back with its country.
pub(crate) fn possible_region(code: u16, national: &str) -> Option<&'static Metadata> {
    DATABASE
        .by_code(&code)?
        .into_iter()
        .find(|metadata| is_possible(metadata, national))
}

/// The data of the main country for a calling code, such as Australia's for +61.
pub(crate) fn main_metadata(code: u16) -> Option<&'static Metadata> {
    let all = DATABASE.by_code(&code)?;

    all.iter()
        .find(|metadata| metadata.is_main_country_for_code())
        .or(all.first())
        .copied()
}

/// The kind of line in `metadata`'s country. libphonenumber's `getNumberTypeHelper`.
pub(crate) fn number_type(metadata: &Metadata, national: &str) -> Type {
    let descriptors = metadata.descriptors();
    let matches = |kind| {
        descriptors
            .get(kind)
            .is_some_and(|descriptor| matches_number(descriptor, national))
    };

    if !matches_number(descriptors.general(), national) {
        return Type::Unknown;
    }

    let kinds = [
        Type::PremiumRate,
        Type::TollFree,
        Type::SharedCost,
        Type::Voip,
        Type::PersonalNumber,
        Type::Pager,
        Type::Uan,
        Type::Voicemail,
    ];
    if let Some(kind) = kinds.into_iter().find(|&kind| matches(kind)) {
        return kind;
    }

    let same_pattern = match (descriptors.fixed_line(), descriptors.mobile()) {
        (Some(fixed), Some(mobile)) => fixed.national_number().as_str() == mobile.national_number().as_str(),
        _ => false,
    };

    if matches(Type::FixedLine) {
        if same_pattern || matches(Type::Mobile) {
            Type::FixedLineOrMobile
        } else {
            Type::FixedLine
        }
    } else if !same_pattern && matches(Type::Mobile) {
        Type::Mobile
    } else {
        Type::Unknown
    }
}

/// libphonenumber's `testNumberLength` for any kind of number.
#[derive(PartialEq)]
enum Length {
    Possible,
    LocalOnly,
    TooShort,
    Invalid,
    TooLong,
}

/// The phone data leaves the general lengths empty, so they're the lengths of every kind.
fn length(metadata: &Metadata, length: usize) -> Length {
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
    let descriptors: Vec<&Descriptor> = kinds
        .into_iter()
        .filter_map(|kind| metadata.descriptors().get(kind))
        .collect();
    let lengths = |of: fn(&Descriptor) -> &[u16]| {
        let mut all: Vec<usize> = descriptors
            .iter()
            .flat_map(|descriptor| of(descriptor).iter().map(|&length| usize::from(length)))
            .collect();
        all.sort_unstable();
        all.dedup();
        all
    };
    let possible = lengths(Descriptor::possible_length);
    let local = lengths(Descriptor::possible_local_length);

    let (Some(&shortest), Some(&longest)) = (possible.first(), possible.last()) else {
        return Length::Invalid;
    };

    if local.contains(&length) && !possible.contains(&length) {
        Length::LocalOnly
    } else if length < shortest {
        Length::TooShort
    } else if length > longest {
        Length::TooLong
    } else if possible.contains(&length) {
        Length::Possible
    } else {
        Length::Invalid
    }
}

/// Whether the length is one the country's numbers can have, local lengths included.
pub(crate) fn is_possible(metadata: &Metadata, national: &str) -> bool {
    matches!(length(metadata, national.len()), Length::Possible | Length::LocalOnly)
}

/// Whether the length is shorter than any number of the country's.
pub(crate) fn is_too_short(metadata: &Metadata, national: &str) -> bool {
    length(metadata, national.len()) == Length::TooShort
}

/// Whether the number can be dialed from abroad. Some countries' freephone numbers can't.
pub(crate) fn is_dialable_from_abroad(metadata: &Metadata, national: &str) -> bool {
    metadata
        .descriptors()
        .no_international()
        .is_none_or(|descriptor| !matches_number(descriptor, national))
}

/// The number as phonenumber holds it. Some 17 digit numbers don't fit its 56 bits.
pub(crate) fn phone_number(
    code: u16,
    national: &str,
    extension: Option<&str>,
    carrier: Option<&str>,
) -> Result<PhoneNumber, Error> {
    // A national number of a single 0 has no leading zero to keep.
    let zeros = national.len() - national.trim_start_matches('0').len().max(1);
    let value: u64 = national.parse().map_err(|_| Error::Invalid)?;
    let national =
        NationalNumber::new(value, u8::try_from(zeros).map_err(|_| Error::Invalid)?).map_err(|_| Error::Invalid)?;
    // phonenumber 0.3 keeps the fields private, but a number deserializes from them.
    serde_json::from_value(serde_json::json!({
        "code": { "value": code, "source": "plus" },
        "national": national,
        "extension": extension,
        "carrier": carrier,
    }))
    .map_err(|_| Error::Invalid)
}

/// Whether the whole number matches a descriptor's pattern and one of its lengths.
fn matches_number(descriptor: &Descriptor, national: &str) -> bool {
    let lengths = descriptor.possible_length();

    (lengths.is_empty() || lengths.iter().any(|&length| usize::from(length) == national.len()))
        && matches_pattern(descriptor, national)
}

/// phonenumber 0.3 only checks that the pattern matches from the start.
fn matches_pattern(descriptor: &Descriptor, national: &str) -> bool {
    cached(&format!("^(?:{})$", descriptor.national_number().as_str())).is_match(national)
}

fn looking_at(pattern: &str) -> Regex {
    cached(&format!("^(?:{pattern})"))
}

fn cached(pattern: &str) -> Regex {
    static CACHE: LazyLock<Mutex<HashMap<String, Regex>>> = LazyLock::new(Mutex::default);
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);

    cache
        .entry(pattern.to_string())
        .or_insert_with(|| {
            RegexBuilder::new(pattern)
                .ignore_whitespace(true)
                .build()
                .expect("the pattern compiles")
        })
        .clone()
}

/// Digits only, with letters read as on a keypad when there are at least three of them, such
/// as `1-800-FLOWERS`.
fn normalize(text: &str) -> String {
    let letters = text.chars().filter(char::is_ascii_alphabetic).count() >= 3;

    text.chars()
        .filter_map(|c| decimal(c).or_else(|| letters.then(|| keypad(c)).flatten()))
        .collect()
}

/// The text with every decimal digit in ASCII, as libphonenumber reads them.
fn ascii_digits(text: &str) -> String {
    text.chars().map(|c| decimal(c).unwrap_or(c)).collect()
}

/// A decimal digit in any script as an ASCII digit: its place in the script's run from 0 to 9.
fn decimal(c: char) -> Option<char> {
    static DIGIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\p{Nd}$").expect("the pattern compiles"));
    let is_digit = |c: char| DIGIT.is_match(c.encode_utf8(&mut [0; 4]));

    if c.is_ascii_digit() {
        return Some(c);
    }
    if !is_digit(c) {
        return None;
    }

    let mut zero = u32::from(c);
    while zero.checked_sub(1).and_then(char::from_u32).is_some_and(is_digit) {
        zero -= 1;
    }

    char::from_digit((u32::from(c) - zero) % 10, 10)
}

fn keypad(c: char) -> Option<char> {
    Some(match c.to_ascii_uppercase() {
        'A'..='C' => '2',
        'D'..='F' => '3',
        'G'..='I' => '4',
        'J'..='L' => '5',
        'M'..='O' => '6',
        'P'..='S' => '7',
        'T'..='V' => '8',
        'W'..='Z' => '9',
        _ => return None,
    })
}
