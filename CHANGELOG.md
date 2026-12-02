# Changelog

All notable changes to this project are documented in this file.

## [0.1.0] - 2026-12-02

Phone numbers for Laravel for Rust.

**Added**
- `Phone`, parsed with `parse`, `parse_lenient` or `str::parse`, which formats as E.164, international, national and RFC 3966.
- `format_for_country` and `format_for_mobile_dialing`, for dialing from another country.
- `country`, `is_of_country`, `calling_code`, `extension`, `number_type`, `is_type` and `is_mobile`.
- `PhoneRule`, a validation rule with countries, a `{field}_country` field, international and lenient modes and kinds of line.
- `Phone` as a database column and in JSON, as E.164 text.
