use laravel::validation::{Field, RuleError, ValidationRule};

use crate::{Phone, PhoneType};

/// Validates a request field as a phone number.
///
/// Without countries, the number needs its `+` and country code. With countries, it must belong
/// to one of them. A field next to the phone named `{field}_country` adds its value to the
/// countries. The whole field must be the number: `invoice +31 6 12345678` fails.
///
/// ```
/// use laravel_phone::PhoneRule;
///
/// #[derive(serde::Deserialize, laravel::validation::Validate)]
/// struct Signup {
///     #[validate(required, PhoneRule::new().country("NL").country("BE").mobile())]
///     phone: String,
/// }
/// ```
#[derive(Clone, Debug, Default)]
pub struct PhoneRule {
    countries: Vec<String>,
    country_field: Option<String>,
    international: bool,
    only_countries: bool,
    lenient: bool,
    types: Vec<PhoneType>,
    not_types: Vec<PhoneType>,
}

impl PhoneRule {
    /// A rule that accepts any valid international number.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a country, such as `NL`. A code that isn't one, such as `UK`, fails every number.
    #[must_use]
    pub fn country(mut self, country: impl Into<String>) -> Self {
        self.countries.push(country.into());
        self
    }

    /// Reads the country from this field, relative to the phone's, instead of `{field}_country`.
    #[must_use]
    pub fn country_field(mut self, field: impl Into<String>) -> Self {
        self.country_field = Some(field.into());
        self
    }

    /// Accepts international numbers from any country.
    #[must_use]
    pub fn international(mut self) -> Self {
        self.international = true;
        self
    }

    /// Makes the rule's countries the only ones a number may belong to. The country field can
    /// only pick one of them, and [`international`](Self::international) no longer applies.
    #[must_use]
    pub fn only_countries(mut self) -> Self {
        self.only_countries = true;
        self
    }

    /// Only checks that the length is possible, as [`Phone::parse_lenient`] does.
    #[must_use]
    pub fn lenient(mut self) -> Self {
        self.lenient = true;
        self
    }

    /// Requires a number of `kind`. Several kinds accept any of them.
    #[must_use]
    pub fn kind(mut self, kind: PhoneType) -> Self {
        self.types.push(kind);
        self
    }

    /// Rejects numbers of `kind`.
    #[must_use]
    pub fn not_kind(mut self, kind: PhoneType) -> Self {
        self.not_types.push(kind);
        self
    }

    /// Requires a mobile number, or one that may be, as in the US.
    #[must_use]
    pub fn mobile(self) -> Self {
        self.kind(PhoneType::Mobile)
    }

    /// Requires a fixed line, or one that may be, as in the US.
    #[must_use]
    pub fn fixed_line(self) -> Self {
        self.kind(PhoneType::FixedLine)
    }

    /// Whether `number` passes, with `field_country` as the value of the country field.
    #[must_use]
    pub fn passes(&self, number: &str, field_country: Option<&str>) -> bool {
        // An unknown country of the rule's own is a typo, so the rule fails closed.
        if !crate::parser::is_written_as_number(number)
            || self.countries.iter().any(|country| crate::metadata(country).is_none())
            || (self.only_countries && self.countries.is_empty())
        {
            return false;
        }

        let listed: Vec<&str> = self.countries.iter().map(String::as_str).collect();
        // An unknown code in the request, such as `mobile`, is dropped, and with `only_countries`
        // so is one the rule doesn't list.
        let field_country = field_country.filter(|&country| {
            crate::metadata(country).is_some()
                && (!self.only_countries
                    || listed
                        .iter()
                        .any(|listed| listed.trim().eq_ignore_ascii_case(country.trim())))
        });
        let countries: Vec<&str> = field_country.into_iter().chain(listed.iter().copied()).collect();
        let parsed = if self.lenient {
            Phone::parse_lenient(number, &countries)
        } else {
            Phone::parse(number, &countries)
        };
        let Ok(phone) = parsed else {
            return false;
        };

        // A lenient number that's only possible belongs to every country it could be from.
        let belongs_to =
            |countries: &[&str]| phone.is_of_country(countries) || (self.lenient && phone.is_possible_in(countries));
        let belongs = if self.only_countries {
            belongs_to(&listed)
        } else {
            self.international || countries.is_empty() || belongs_to(&countries)
        };

        belongs
            && (self.types.is_empty() || self.types.iter().any(|&kind| phone.is_type(kind)))
            && !self.not_types.iter().any(|&kind| phone.is_type(kind))
    }
}

impl ValidationRule for PhoneRule {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let invalid = || field.reject("The :attribute field must be a valid phone number.");
        let Some(number) = field.value.and_then(|value| value.as_str()) else {
            return Err(invalid());
        };
        let country_field = self.country_field.clone().unwrap_or_else(|| {
            let name = field.name.rsplit('.').next().unwrap_or(field.name);
            format!("{name}_country")
        });

        // A country field that isn't text fails the number rather than the request.
        let field_country = match field.get(&country_field) {
            None => None,
            Some(value) => match value.as_str() {
                Some(country) => Some(country),
                None if value.is_null() => None,
                None => return Err(invalid()),
            },
        };

        if self.passes(number, field_country) {
            Ok(())
        } else {
            Err(invalid())
        }
    }
}
