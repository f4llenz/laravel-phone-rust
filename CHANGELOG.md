# Changelog

All notable changes to this project are documented in this file.

## Unreleased

**Added**
- `PhoneRule::only_countries`, which keeps the request's country field from adding a country.
- `tel:` URIs, such as `tel:+31-20-123-4567;ext=12`, parse. Every parameter must follow RFC 3966, `phone-context`, `ext` and `isub` may each come once, and a `phone-context` must be a `+` number or a domain name. An extension after the `phone-context` is kept. A URI without subscriber digits fails.

**Changed**
- `PhoneRule::country` with a code that isn't one, such as `UK`, fails every number instead of being skipped.
- Reading a `Phone` from JSON or a column takes E.164 digits as written and checks the length is possible, as `parse_lenient` does, so every phone written reads back the same.
- `format_for_mobile_dialing` and `format_for_country` dial North American numbers with the leading 1 within their own country too.
- `+999123456` and other unknown calling codes fail with `Error::Invalid`.
- `PhoneRule` needs the whole field to be a number, so `invoice +31 6 12345678` fails. It reads the punctuation the parser reads, such as the U+2010 hyphen, and vanity numbers such as `+1-800-FLOWERS`, and two digits alone, such as `12`. `Phone::parse` still pulls the number out of text.
- `format_for_mobile_dialing` follows libphonenumber for Brazil, Mexico, Chile and Uzbekistan, and is empty where a phone can't dial the number.
- A leniently parsed number that's only possible takes the first country sharing its calling code whose numbers can have its length, on parse and on read.
- Text longer than 250 characters isn't read.

**Fixed**
- Numbers with significant leading zeros, such as `+39 02 36618300`, keep their country and kind of line. Italian national numbers parse, and Vatican and Benin numbers get theirs.
- Digits that belong to the number aren't stripped as a national prefix or calling code, as in `+7 800 123 45 67` or Rwanda's `250 123 456`.
- A country only reads its own international prefix. `0031 6 12345678` from Belgium is Dutch and `0039 02 36618300` from the Netherlands keeps Italy's zero. A lenient US rule no longer accepts Canadian numbers.
- `format_for_mobile_dialing` leaves the extension out.
- Spaces around a number are trimmed.
- A lenient Kazakh number, such as `12345` with `KZ`, reads back from JSON and a column.
- A lenient 17 digit number too large to hold fails with `Error::Invalid` instead of panicking.
- `extension`, `extensión` and the decomposed accent read as extension words.
- A carrier code, such as Brazil's `21` in `021 11 2345-6789` or `55 021 11 2345-6789`, is kept for national formatting and dialing.
- Decimal digits in any script, such as Devanagari, read as digits, so none are dropped.

## [0.1.0] - 2026-12-02

Phone numbers for Laravel for Rust.

**Added**
- `Phone`, parsed with `parse`, `parse_lenient` or `str::parse`, which formats as E.164, international, national and RFC 3966.
- `format_for_country` and `format_for_mobile_dialing`, for dialing from another country.
- `country`, `is_of_country`, `calling_code`, `extension`, `number_type`, `is_type` and `is_mobile`.
- `PhoneRule`, a validation rule with countries, a `{field}_country` field, international and lenient modes and kinds of line.
- `Phone` as a database column and in JSON, as E.164 text.
