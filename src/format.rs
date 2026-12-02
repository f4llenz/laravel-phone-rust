//! Formatting for a call from another country, which phonenumber 0.3 doesn't have. It follows
//! libphonenumber's `formatOutOfCountryCallingNumber` for numbers without carrier codes.

use phonenumber::country::Id;
use phonenumber::metadata::DATABASE;

use crate::{Error, Phone};

/// The calling code the US, Canada and the Caribbean share.
pub(crate) const NANPA: u16 = 1;

pub(crate) fn for_country(phone: &Phone, from: Id) -> Result<String, Error> {
    let metadata = DATABASE
        .by_id(from.as_ref())
        .ok_or_else(|| Error::UnknownCountry(from.as_ref().to_string()))?;
    let code = phone.calling_code();

    // Within North America, a call dials 1 and the national number, within a country too.
    if code == NANPA && metadata.country_code() == NANPA {
        return Ok(format!("{NANPA} {}", phone.national()));
    }

    if phone.country_id() == Some(from) {
        return Ok(phone.national());
    }

    // Countries that share a calling code, such as the UK and Jersey, dial each other nationally.
    if code == metadata.country_code() {
        return Ok(phone.national());
    }

    let international = phone.international();
    let Some(prefix) = international_prefix(metadata) else {
        return Ok(international);
    };

    Ok(format!("{prefix} {}", international.trim_start_matches('+')))
}

/// The digits a country dials before another country's code, such as `00` or `011`.
fn international_prefix(metadata: &phonenumber::Metadata) -> Option<String> {
    if let Some(prefix) = metadata.preferred_international_prefix() {
        return Some(prefix.to_string());
    }

    let pattern = metadata.international_prefix()?.as_str();

    pattern
        .bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| pattern.to_string())
}

#[cfg(test)]
mod tests {
    use crate::Phone;

    #[test]
    fn countries_dial_with_their_own_prefix() {
        let belgian = Phone::parse("012/34.56.78", &["BE"]).unwrap();
        let american = Phone::parse("+1 650 253 0000", &[]).unwrap();

        assert_eq!(belgian.format_for_country("BE").unwrap(), "012 34 56 78");
        assert_eq!(belgian.format_for_country("nl").unwrap(), "00 32 12 34 56 78");
        assert_eq!(belgian.format_for_country("US").unwrap(), "011 32 12 34 56 78");
        assert_eq!(american.format_for_country("CA").unwrap(), "1 (650) 253-0000");
        assert_eq!(american.format_for_country("NL").unwrap(), "00 1 650-253-0000");
    }

    #[test]
    fn countries_sharing_a_calling_code_dial_nationally() {
        let british = Phone::parse("+44 7400 123456", &[]).unwrap();

        assert_eq!(british.format_for_country("JE").unwrap(), "07400 123456");
    }

    #[test]
    fn numbers_without_a_country_dial_with_the_caller_prefix() {
        let freephone = Phone::parse("+800 1234 5678", &[]).unwrap();

        assert_eq!(freephone.format_for_country("NL").unwrap(), "00 800 1234 5678");
    }
}
