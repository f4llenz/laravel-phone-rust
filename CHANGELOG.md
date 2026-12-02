# Changelog

All notable changes to this project are documented in this file.

## Unreleased

**Added**
- `PhoneRule::only_countries`, which keeps the request's country field from adding a country.
- `tel:` URIs, such as `tel:+31-20-123-4567;ext=12`, parse.

**Changed**
- `PhoneRule::country` with a code that isn't one, such as `UK`, fails every number instead of being skipped.
- Reading a `Phone` from JSON or a column checks the length is possible, as `parse_lenient` does, so a leniently parsed phone reads back.
- `format_for_mobile_dialing` and `format_for_country` dial North American numbers with the leading 1 within their own country too.
- `+999123456` and other unknown calling codes fail with `Error::Invalid`.

**Fixed**
- Numbers with significant leading zeros, such as `+39 02 36618300`, keep their country and kind of line. Italian national numbers parse, and Vatican and Benin numbers get theirs.
- Digits that belong to the number aren't stripped as a national prefix or calling code, as in `+7 800 123 45 67` or Rwanda's `250 123 456`.
- A country only reads its own international prefix. `0031 6 12345678` from Belgium is Dutch and `0039 02 36618300` from the Netherlands keeps Italy's zero. A lenient US rule no longer accepts Canadian numbers.
- `format_for_mobile_dialing` leaves the extension out.
- Spaces around a number are trimmed.

## [0.1.0] - 2026-12-02

Phone numbers for Laravel for Rust.

**Added**
- `Phone`, parsed with `parse`, `parse_lenient` or `str::parse`, which formats as E.164, international, national and RFC 3966.
- `format_for_country` and `format_for_mobile_dialing`, for dialing from another country.
- `country`, `is_of_country`, `calling_code`, `extension`, `number_type`, `is_type` and `is_mobile`.
- `PhoneRule`, a validation rule with countries, a `{field}_country` field, international and lenient modes and kinds of line.
- `Phone` as a database column and in JSON, as E.164 text.
