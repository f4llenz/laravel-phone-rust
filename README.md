# Laravel Phone for Rust

[![crates.io](https://img.shields.io/crates/v/laravel-phone-rust.svg?style=flat-square)](https://crates.io/crates/laravel-phone-rust)
[![docs.rs](https://img.shields.io/docsrs/laravel-phone-rust?style=flat-square)](https://docs.rs/laravel-phone-rust)

Phone number validation, formatting and database columns, for [Laravel for Rust](https://laravel.com/rust). The number data is Google's libphonenumber, through the [`phonenumber`](https://crates.io/crates/phonenumber) crate.

## Installation

Requires Rust 1.99 and `laravel-rust` 0.1.

```sh
cargo add laravel-phone-rust
```

The crate is imported as `laravel_phone`. It has no service provider or config. For database columns, turn on the `database` feature:

```sh
cargo add laravel-phone-rust --features database
```

## Usage

A `Phone` is a number that parsed and is valid, so formatting it can't fail:

```rust
use laravel_phone::{Phone, PhoneType};

let phone = Phone::parse("06 12345678", &["NL"])?;

assert_eq!(phone.e164(), "+31612345678");
assert_eq!(phone.international(), "+31 6 12345678");
assert_eq!(phone.national(), "06 12345678");
assert_eq!(phone.rfc3966(), "tel:+31-6-12345678");
assert_eq!(phone.country(), Some("NL"));
assert_eq!(phone.number_type(), PhoneType::Mobile);
# Ok::<(), laravel_phone::Error>(())
```

A number with a `+` and its country code reads as written, whatever countries you pass. A national number reads in each country in turn, and the first country it's valid in wins. A number dialed with a country's international prefix, such as `0031 6 12345678` from Belgium, keeps its own country. Country codes are ISO 3166 letters in either case. `UK` isn't one; the United Kingdom is `GB`.

Spaces around the number are ignored, and a `tel:` URI such as `tel:+31-20-123-4567;ext=12` reads too.

```rust
use laravel_phone::{Error, Phone};

let belgian = Phone::parse("012/34.56.78", &["NL", "be"])?;
assert_eq!(belgian.country(), Some("BE"));

let french: Phone = "+33 1 42 76 49 78".parse()?;
assert_eq!(french.country(), Some("FR"));

assert_eq!(Phone::parse("012345678", &[]), Err(Error::NoCountry));
assert_eq!(Phone::parse("012345678", &["NL"]), Err(Error::Invalid));
# Ok::<(), laravel_phone::Error>(())
```

Two phones are equal when their E.164 forms are, however they were written.

### Validation

`PhoneRule` validates a request field:

```rust
use laravel_phone::PhoneRule;

#[derive(serde::Deserialize, laravel::validation::Validate)]
#[validate(anyone)]
struct Signup {
    #[validate(required, PhoneRule::new().country("NL").country("BE").mobile())]
    phone: String,
}
```

- Without countries, the number needs its `+` and country code.
- With countries, a national number must be valid in one of them, and an international number must belong to one. `.international()` accepts international numbers from any country.
- A field next to the phone named `{field}_country`, such as `phone_country`, adds its value to the countries. `.country_field("address.country")` reads another field instead. A country field can't add rules: an unknown code, such as `mobile` or `UK`, is skipped.
- `.only_countries()` makes the rule's countries an allowlist. The country field then only picks which of them reads a national number first, and `.international()` no longer applies.
- A country the rule is given that isn't a code, such as `.country("UK")`, fails every number, so a typo can't open the rule up.
- `.mobile()`, `.fixed_line()`, `.kind(PhoneType::TollFree)` and `.not_kind(...)` check the kind of line.
- `.lenient()` only checks the length, as `Phone::parse_lenient` does. A country the number is valid in still wins.
- The whole field must be the number: digits with the punctuation the parser reads, such as spaces, dashes, dots, slashes and brackets, an optional `+`, a vanity word such as `+1-800-FLOWERS`, and an extension, or a `tel:` URI with valid RFC 3966 parameters. `invoice +31 6 12345678` fails, though `Phone::parse` pulls the number out of it, as libphonenumber does.

A failed number gets `The :attribute field must be a valid phone number.`

### Database columns

A `Phone` column holds E.164 text, such as `+31612345678`, which stays unique however the number was typed:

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

It serializes to JSON as the same E.164 string. Reading one back, from JSON or a column, takes the E.164 digits as written and only checks the length is possible, as `parse_lenient` does, so every phone written reads back the same. Validate input with `PhoneRule` or `Phone::parse`.

### Formatting for another country

```rust
use laravel_phone::Phone;

let phone = Phone::parse("012/34.56.78", &["BE"])?;

assert_eq!(phone.format_for_country("BE")?, "012 34 56 78");
assert_eq!(phone.format_for_country("NL")?, "00 32 12 34 56 78");
assert_eq!(phone.format_for_country("US")?, "011 32 12 34 56 78");
assert_eq!(phone.format_for_mobile_dialing("BE")?, "012345678");
assert_eq!(phone.format_for_mobile_dialing("NL")?, "+3212345678");
# Ok::<(), laravel_phone::Error>(())
```

### Kinds of line

`number_type()` is `Mobile`, `FixedLine`, `FixedLineOrMobile`, `TollFree`, `PremiumRate`, `SharedCost`, `Voip`, `PersonalNumber`, `Pager`, `Uan`, `Voicemail` or `Unknown`. Some countries, such as the US, don't tell mobile and fixed lines apart by number. Their numbers are `FixedLineOrMobile`, and `is_type` counts them as both:

```rust
use laravel_phone::{Phone, PhoneType};

let phone: Phone = "+1 650 253 0000".parse()?;

assert_eq!(phone.number_type(), PhoneType::FixedLineOrMobile);
assert!(phone.is_mobile());
assert!(phone.is_type(PhoneType::FixedLine));
# Ok::<(), laravel_phone::Error>(())
```

## Limits

- A number is valid when it's in a range the libphonenumber data says a country has handed out. The data is version 9.0.33. A new range, or a number made up for a test, can be rejected; `parse_lenient` accepts any possible length.
- `format_for_country` doesn't add carrier codes, which some countries in Latin America dial.
- `format_for_mobile_dialing` follows libphonenumber's `formatNumberForMobileDialing`: national digits within the number's own country and E.164 from elsewhere, without the extension. North American numbers, and Mexican, Chilean and Uzbek lines, dial as E.164 at home too. It's an empty string where libphonenumber has no dial string: a Brazilian line within Brazil without a carrier code, or a number that can't be called from abroad, such as Kazakhstan's `+7 751 123 4567`.
- A number that's only possible, not valid, takes the first country sharing its calling code whose numbers can have its length, so it reads back the same. With `+1`, that's the US: `parse_lenient("1234567", &["CA"])` is American. A lenient rule for `CA` still accepts it.
- Text longer than 250 characters isn't read, as in libphonenumber.
- A national number only reads in a country it belongs to. With `US`, the Canadian `613 555 0123` is invalid rather than Canadian, and with `JE` a UK freephone number is too.
- Non-geographic numbers, such as `+800` freephone numbers, have no country.

## Testing

```sh
cargo test --all-features
```

`tests/database.rs` writes a `Phone` column to SQLite and reads it back, so it runs with the `database` feature. `tests/phone.rs` covers the cases users of phone libraries run into most: numbers with a country code and a country hint, calling codes shared by several countries, equality, extensions, the kinds of line and lenient parsing. `tests/laravel.rs` validates requests in an application, including numbers in lists.

## Credits

- [Mischa Sigtermans](https://github.com/mischasigtermans)

## License

MIT
