# Changelog

## [0.2.0] - 2026-12-02

**Added**
- `PhoneRule::only_countries`, so the request can't add a country.
- `tel:` URIs parse, such as `tel:+31-20-123-4567;ext=12`.

**Changed**
- `PhoneRule::country("UK")` and other unknown codes fail every number.
- `PhoneRule` needs the whole field to be a number, so `invoice +31 6 12345678` fails.
- Every `Phone` written to JSON or a column reads back the same.
- `format_for_mobile_dialing` follows libphonenumber, and is empty where a phone can't dial the number.
- North American numbers dial the leading 1 at home too.
- Unknown calling codes, such as `+999123456`, fail with `Error::Invalid`.
- Text longer than 250 characters isn't read.

**Fixed**
- Significant leading zeros, such as in `+39 02 36618300`, are kept.
- Digits that belong to the number aren't stripped as a prefix, as in `+7 800 123 45 67`.
- `0031 6 12345678` from Belgium is Dutch.
- Brazilian carrier codes are kept.
- Digits in any script, such as Devanagari, read as digits.
- `extension` and `extensión` read as extension words.
- Spaces around a number are trimmed.
- A 17 digit number too large to hold fails instead of panicking.

## [0.1.0] - 2026-12-02

Phone numbers for Laravel for Rust.

**Added**
- `Phone`, parsed with `parse`, `parse_lenient` or `str::parse`, which formats as E.164, international, national and RFC 3966.
- `format_for_country` and `format_for_mobile_dialing`, for dialing from another country.
- `country`, `is_of_country`, `calling_code`, `extension`, `number_type`, `is_type` and `is_mobile`.
- `PhoneRule`, a validation rule with countries, a `{field}_country` field, international and lenient modes and kinds of line.
- `Phone` as a database column and in JSON, as E.164 text.
