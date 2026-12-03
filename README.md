# Laravel Phone for Rust

[![crates.io](https://img.shields.io/crates/v/laravel-phone-rust.svg?style=flat-square)](https://crates.io/crates/laravel-phone-rust)
[![docs.rs](https://img.shields.io/docsrs/laravel-phone-rust?style=flat-square)](https://docs.rs/laravel-phone-rust)

Laravel Phone for Rust validates, formats and stores phone numbers in a [Laravel for Rust](https://laravel.com/rust) app.

Try it live on [mischa.sigtermans.me](https://mischa.sigtermans.me/project/laravel-phone-rust#demo).

For [Laravel Go](https://laravel.com/go), see [laravel-phone-go](https://github.com/f4llenz/laravel-phone-go).

## Installation

Requires Rust 1.99 and `laravel-rust` 0.1.

```sh
cargo add laravel-phone-rust
```

The crate is imported as `laravel_phone`. For database columns, turn on the `database` feature.

## Usage

```rust
use laravel_phone::{Error, Phone, PhoneType};

let phone = Phone::parse("06 12345678", &["NL"])?;

assert_eq!(phone.e164(), "+31612345678");
assert_eq!(phone.international(), "+31 6 12345678");
assert_eq!(phone.national(), "06 12345678");
assert_eq!(phone.rfc3966(), "tel:+31-6-12345678");
assert_eq!(phone.country(), Some("NL"));
assert_eq!(phone.number_type(), PhoneType::Mobile);

let french: Phone = "+33 1 42 76 49 78".parse()?;
assert_eq!(french.country(), Some("FR"));

assert_eq!(Phone::parse("012345678", &[]), Err(Error::NoCountry));
# Ok::<(), laravel_phone::Error>(())
```

A number with a `+` reads as written. A national number reads in each country in turn, and the first one it's valid in wins. A `tel:` URI reads too. `parse_lenient` only checks the length.

US numbers are `FixedLineOrMobile`, and `is_type` counts them as both.

## Validation

```rust
use laravel_phone::PhoneRule;

#[derive(serde::Deserialize, laravel::validation::Validate)]
#[validate(anyone)]
struct Signup {
    #[validate(required, PhoneRule::new().country("NL").country("BE").mobile())]
    phone: String,
}
```

- Without countries, the number needs its `+` and country code. With countries, it must belong to one.
- A `phone_country` field next to `phone` adds a country. `.country_field("address.country")` reads another field.
- `.only_countries()` stops the request from adding a country.
- `.international()` accepts international numbers from any country.
- `.mobile()`, `.fixed_line()`, `.kind(...)` and `.not_kind(...)` check the kind of line.
- `.lenient()` only checks the length.
- The whole field must be the number, so `invoice +31 6 12345678` fails.
- A country the rule doesn't know, such as `UK`, fails every number.

A failed number gets `The :attribute field must be a valid phone number.`

## Database columns

A `Phone` column holds E.164 text, such as `+31612345678`:

```rust
use laravel::model::model;
use laravel::time::Timestamp;
use laravel_phone::Phone;

#[model]
pub struct Contact {
    pub id: i64,
    pub phone: Phone,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
```

JSON uses the same string. Reading only checks the length, so every phone written reads back the same. Validate input with `PhoneRule`.

## Formatting for another country

```rust
use laravel_phone::Phone;

let phone = Phone::parse("012/34.56.78", &["BE"])?;

assert_eq!(phone.format_for_country("NL")?, "00 32 12 34 56 78");
assert_eq!(phone.format_for_country("US")?, "011 32 12 34 56 78");
assert_eq!(phone.format_for_mobile_dialing("BE")?, "012345678");
assert_eq!(phone.format_for_mobile_dialing("NL")?, "+3212345678");
# Ok::<(), laravel_phone::Error>(())
```

## Limits

- Validity follows libphonenumber's data, version 9.0.33, so a brand-new range can fail.
- `format_for_country` doesn't add carrier codes.
- `format_for_mobile_dialing` is empty where a phone can't dial the number.
- With `US`, the Canadian `613 555 0123` is invalid rather than Canadian.
- A lenient `+1` number that's only possible is American.
- Non-geographic numbers, such as `+800`, have no country.
- Text longer than 250 characters isn't read.

## License

MIT
