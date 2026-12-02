//! Parsing, formatting and types, with the cases laravel-phone's users have run into.

use laravel_phone::{Error, Phone, PhoneRule, PhoneType};

#[test]
fn national_numbers_read_in_the_first_country_they_are_valid_in() {
    let phone = Phone::parse("012/34.56.78", &["NL", "be"]).unwrap();

    assert_eq!(phone.e164(), "+3212345678");
    assert_eq!(phone.international(), "+32 12 34 56 78");
    assert_eq!(phone.national(), "012 34 56 78");
    assert_eq!(phone.rfc3966(), "tel:+32-12-34-56-78");
    assert_eq!(phone.country(), Some("BE"));
    assert_eq!(phone.calling_code(), 32);

    assert_eq!(Phone::parse("012345678", &["NL", "DE"]), Err(Error::Invalid));
    assert_eq!(Phone::parse("012345678", &[]), Err(Error::NoCountry));
    assert_eq!(Phone::parse("012345678", &["UK", "AQ"]), Err(Error::NoCountry));
    assert_eq!(Phone::parse("foo", &["NL"]), Err(Error::NotANumber));
}

#[test]
fn international_numbers_keep_their_own_country() {
    // A country hint mustn't strip a national prefix from a number with its code: phonenumber
    // 0.3 turns +33 1 42 76 49 78 read in the US into +33 42 76 49 78.
    let french = Phone::parse("+33 1 42 76 49 78", &["US"]).unwrap();
    assert_eq!(french.e164(), "+33142764978");
    assert_eq!(french.country(), Some("FR"));

    // +1 belongs to several countries; the number decides which.
    assert_eq!(Phone::parse("+1 613 555 0123", &[]).unwrap().country(), Some("CA"));
    assert_eq!(Phone::parse("+1 650 253 0000", &[]).unwrap().country(), Some("US"));

    assert_eq!(Phone::parse("+321234", &[]), Err(Error::Invalid));
    assert!(Phone::parse("+12345678901234", &[]).is_err());
}

#[test]
fn a_shared_calling_code_reads_only_in_its_own_country() {
    // 613 is a Canadian area code: in a US-only list it's invalid, with Canada it's Canadian.
    assert_eq!(Phone::parse("613 555 0123", &["US"]), Err(Error::Invalid));
    assert_eq!(
        Phone::parse("613 555 0123", &["US", "CA"]).unwrap().country(),
        Some("CA")
    );
}

#[test]
fn equal_numbers_are_equal_however_they_are_written() {
    let one = Phone::parse("06 12345678", &["NL"]).unwrap();
    let two: Phone = "+31 (0)6-1234 5678".parse().unwrap();
    let three: Phone = "+31612345679".parse().unwrap();

    assert_eq!(one, two);
    assert_ne!(one, three);
    assert_eq!(one.to_string(), "+31612345678");
}

#[test]
fn extensions_stay_out_of_e164() {
    let phone: Phone = "+31 20 123 4567 ext. 12".parse().unwrap();

    assert_eq!(phone.e164(), "+31201234567");
    assert_eq!(phone.extension(), Some("12"));
    assert_eq!(phone.rfc3966(), "tel:+31-20-123-4567;ext=12");
}

#[test]
fn types_treat_fixed_line_or_mobile_as_both() {
    let dutch_mobile = Phone::parse("06 12345678", &["NL"]).unwrap();
    let dutch_line = Phone::parse("020 123 4567", &["NL"]).unwrap();
    let american: Phone = "+1 650 253 0000".parse().unwrap();
    let freephone = Phone::parse("0800 0123", &["NL"]).unwrap();

    assert!(dutch_mobile.is_mobile() && !dutch_mobile.is_type(PhoneType::FixedLine));
    assert!(!dutch_line.is_mobile() && dutch_line.is_type(PhoneType::FixedLine));
    assert_eq!(american.number_type(), PhoneType::FixedLineOrMobile);
    assert!(american.is_mobile() && american.is_type(PhoneType::FixedLine));
    assert_eq!(freephone.number_type(), PhoneType::TollFree);

    assert_eq!("FIXED_LINE".parse(), Ok(PhoneType::FixedLine));
    assert_eq!("landline".parse::<PhoneType>(), Err(()));
    assert_eq!(PhoneType::FixedLineOrMobile.to_string(), "fixed_line_or_mobile");
    assert_eq!(serde_json::to_string(&PhoneType::TollFree).unwrap(), r#""toll_free""#);
}

#[test]
fn lenient_parsing_checks_the_length_only() {
    // A length Australia's numbers have, in no range it has handed out.
    assert_eq!(Phone::parse("12345678", &["AU"]), Err(Error::Invalid));
    assert_eq!(Phone::parse_lenient("12345678", &["AU"]).unwrap().country(), Some("AU"));
    assert_eq!(Phone::parse_lenient("123", &["AU"]), Err(Error::Invalid));

    // With its country code too.
    assert_eq!(Phone::parse("+61 1234 5678", &[]), Err(Error::Invalid));
    assert_eq!(
        Phone::parse_lenient("+61 1234 5678", &[]).unwrap().country(),
        Some("AU")
    );
    assert_eq!(Phone::parse_lenient("+61 123", &[]), Err(Error::Invalid));

    // A country the number is valid in wins over an earlier one where it's only possible.
    // 0470 12 34 56 has a Dutch length, but only Belgium hands it out.
    assert_eq!(
        Phone::parse_lenient("0470 12 34 56", &["NL", "BE"]).unwrap().country(),
        Some("BE")
    );
}

#[test]
fn equal_phones_hash_alike() {
    let phones: std::collections::HashSet<Phone> = [
        Phone::parse("06 12345678", &["NL"]).unwrap(),
        "+31612345678".parse().unwrap(),
        "+31612345679".parse().unwrap(),
    ]
    .into();

    assert_eq!(phones.len(), 2);
}

#[test]
fn freephone_numbers_belong_to_no_country() {
    let freephone: Phone = "+800 1234 5678".parse().unwrap();

    assert_eq!(freephone.country(), None);
    assert!(!freephone.is_of_country(&["NL"]));
    assert!(!PhoneRule::new().country("NL").passes("+800 1234 5678", None));
    assert!(PhoneRule::new().passes("+800 1234 5678", None));
}

#[test]
fn mobile_dialing_uses_national_digits_at_home_only() {
    let belgian = Phone::parse("012/34.56.78", &["BE"]).unwrap();

    assert_eq!(belgian.format_for_mobile_dialing("BE").unwrap(), "012345678");
    assert_eq!(belgian.format_for_mobile_dialing("nl").unwrap(), "+3212345678");

    // An extension can't be dialed with the number.
    let office: Phone = "+31 20 123 4567 ext. 12".parse().unwrap();
    assert_eq!(office.format_for_mobile_dialing("NL").unwrap(), "0201234567");
    assert_eq!(office.format_for_mobile_dialing("BE").unwrap(), "+31201234567");

    // Within North America, phones dial the leading 1.
    let american: Phone = "+1 650 253 0000".parse().unwrap();
    assert_eq!(american.format_for_mobile_dialing("US").unwrap(), "+16502530000");
    assert_eq!(american.format_for_country("US").unwrap(), "1 (650) 253-0000");
    assert_eq!(
        belgian.format_for_country("UK"),
        Err(Error::UnknownCountry("UK".into()))
    );
}

#[test]
fn countries_dial_with_their_own_prefix() {
    let belgian = Phone::parse("012/34.56.78", &["BE"]).unwrap();
    let american = Phone::parse("+1 650 253 0000", &[]).unwrap();
    let british = Phone::parse("+44 7400 123456", &[]).unwrap();
    let freephone = Phone::parse("+800 1234 5678", &[]).unwrap();

    assert_eq!(belgian.format_for_country("BE").unwrap(), "012 34 56 78");
    assert_eq!(belgian.format_for_country("nl").unwrap(), "00 32 12 34 56 78");
    assert_eq!(belgian.format_for_country("US").unwrap(), "011 32 12 34 56 78");
    assert_eq!(american.format_for_country("CA").unwrap(), "1 (650) 253-0000");
    assert_eq!(american.format_for_country("NL").unwrap(), "00 1 650-253-0000");
    // Countries sharing a calling code dial each other nationally.
    assert_eq!(british.format_for_country("JE").unwrap(), "07400 123456");
    assert_eq!(freephone.format_for_country("NL").unwrap(), "00 800 1234 5678");
}

#[test]
fn phones_serialize_as_e164() {
    let phone = Phone::parse("06 12345678", &["NL"]).unwrap();

    assert_eq!(serde_json::to_string(&phone).unwrap(), r#""+31612345678""#);
    assert_eq!(serde_json::from_str::<Phone>(r#""+31612345678""#).unwrap(), phone);
    assert!(serde_json::from_str::<Phone>(r#""0612345678""#).is_err());
}

#[test]
fn a_lenient_phone_reads_back() {
    let phone = Phone::parse_lenient("12345678", &["AU"]).unwrap();
    let json = serde_json::to_string(&phone).unwrap();

    assert_eq!(json, r#""+6112345678""#);
    assert_eq!(serde_json::from_str::<Phone>(&json).unwrap(), phone);
    assert!(serde_json::from_str::<Phone>(r#""+61123""#).is_err());
}

#[test]
fn the_rule_combines_countries_types_and_international() {
    let dutch = PhoneRule::new().country("NL");

    assert!(dutch.passes("06 12345678", None));
    assert!(dutch.passes("+31 6 12345678", None));
    assert!(!dutch.passes("+32 470 12 34 56", None));
    assert!(dutch.clone().international().passes("+32 470 12 34 56", None));
    assert!(!dutch.clone().international().passes("012 34 56 78", None));

    // The country field adds to the rule's countries.
    assert!(dutch.passes("012 34 56 78", Some("be")));
    assert!(dutch.passes("06 12345678", Some("BE")));
    // A country field can't add a type constraint.
    assert!(dutch.passes("020 123 4567", Some("mobile")));

    assert!(PhoneRule::new().passes("+1 650 253 0000", None));
    assert!(!PhoneRule::new().passes("0612345678", None));
    assert!(!dutch.clone().mobile().passes("020 123 4567", None));
    assert!(dutch.clone().not_kind(PhoneType::Mobile).passes("020 123 4567", None));
    assert!(
        !PhoneRule::new()
            .not_kind(PhoneType::Mobile)
            .passes("+1 650 253 0000", None)
    );

    let australian = PhoneRule::new().country("AU");
    assert!(!australian.passes("12345678", None));
    assert!(australian.lenient().passes("12345678", None));
}

#[test]
fn the_rule_requires_any_of_its_kinds() {
    let dutch = PhoneRule::new().country("NL");

    assert!(!dutch.clone().fixed_line().passes("06 12345678", None));
    assert!(dutch.clone().fixed_line().passes("020 123 4567", None));
    assert!(PhoneRule::new().fixed_line().passes("+1 650 253 0000", None));

    assert!(!dutch.clone().mobile().passes("0800 0123", None));
    assert!(
        dutch
            .kind(PhoneType::TollFree)
            .kind(PhoneType::Mobile)
            .passes("0800 0123", None)
    );
}

#[test]
fn the_rule_skips_unknown_country_codes_from_the_request() {
    assert!(PhoneRule::new().passes("+31 6 12345678", Some("mobile")));
    assert!(PhoneRule::new().country("NL").passes("06 12345678", Some("  ")));
}

#[test]
fn the_rule_fails_closed_on_an_unknown_country_of_its_own() {
    // `UK` isn't a code, so the rule turns everything away rather than accepting any country.
    assert!(!PhoneRule::new().country("UK").passes("+44 7400 123456", None));
    assert!(!PhoneRule::new().country("UK").passes("07400 123456", None));
    assert!(
        !PhoneRule::new()
            .country("GB")
            .country("UK")
            .passes("+44 7400 123456", None)
    );
    assert!(PhoneRule::new().country("GB").passes("+44 7400 123456", None));
}

#[test]
fn only_countries_keeps_the_request_from_widening_the_rule() {
    let dutch = PhoneRule::new().country("NL");

    // By default the country field adds a country.
    assert!(dutch.passes("+32 470 12 34 56", Some("BE")));
    assert!(dutch.passes("0470 12 34 56", Some("BE")));

    let only = dutch.clone().only_countries();
    assert!(!only.passes("+32 470 12 34 56", Some("BE")));
    assert!(!only.passes("0470 12 34 56", Some("BE")));
    assert!(!only.clone().international().passes("+32 470 12 34 56", None));
    assert!(only.passes("06 12345678", Some("BE")));
    assert!(only.passes("+31 6 12345678", None));

    // Within the list, the field still picks the country that reads a national number.
    let benelux = PhoneRule::new().country("NL").country("BE").only_countries();
    assert!(benelux.passes("0470 12 34 56", Some("be")));
    assert!(!PhoneRule::new().only_countries().passes("+31 6 12345678", None));
}

#[test]
fn significant_leading_zeros_keep_their_country_and_type() {
    let milan: Phone = "+39 02 36618300".parse().unwrap();
    assert_eq!(milan.e164(), "+390236618300");
    assert_eq!(milan.country(), Some("IT"));
    assert_eq!(milan.number_type(), PhoneType::FixedLine);
    assert_eq!(Phone::parse("02 36618300", &["IT"]).unwrap(), milan);
    assert_eq!(milan.national(), "02 3661 8300");

    // +39 06 698 is the Vatican's range within Rome's area code.
    let vatican = Phone::parse("06 698 12345", &["VA"]).unwrap();
    assert_eq!(vatican.e164(), "+390669812345");
    assert_eq!(vatican.country(), Some("VA"));
    assert_eq!(vatican.number_type(), PhoneType::FixedLine);
    assert_eq!("+39 06 698 12345".parse::<Phone>().unwrap().country(), Some("VA"));

    let benin = Phone::parse("01 90 01 12 34", &["BJ"]).unwrap();
    assert_eq!(benin.e164(), "+2290190011234");
    assert_eq!(benin.country(), Some("BJ"));
    assert_eq!(benin.number_type(), PhoneType::Mobile);
}

#[test]
fn digits_that_belong_to_the_number_arent_stripped_as_prefixes() {
    let russian: Phone = "+78001234567".parse().unwrap();
    assert_eq!(russian.e164(), "+78001234567");
    assert_eq!(russian.country(), Some("RU"));
    assert_eq!(russian.number_type(), PhoneType::TollFree);
    assert_eq!(Phone::parse("8 (800) 123-45-67", &["RU"]).unwrap(), russian);

    let lithuanian: Phone = "+37080012345".parse().unwrap();
    assert_eq!(lithuanian.country(), Some("LT"));
    assert_eq!(lithuanian.number_type(), PhoneType::TollFree);

    // Rwanda's code is 250, and so is the start of this national number.
    let rwandan = Phone::parse("250 123 456", &["RW"]).unwrap();
    assert_eq!(rwandan.e164(), "+250250123456");
    assert_eq!(rwandan, "+250250123456".parse().unwrap());

    // The hint's code without a `+` still reads as one where the digits aren't a number.
    assert_eq!(Phone::parse("31 6 12345678", &["NL"]).unwrap().e164(), "+31612345678");
}

#[test]
fn a_hint_only_reads_its_own_international_prefix() {
    let dutch = Phone::parse("0031 6 12345678", &["BE"]).unwrap();
    assert_eq!(dutch.e164(), "+31612345678");
    assert_eq!(dutch.country(), Some("NL"));
    assert_eq!(
        Phone::parse_lenient("0031 6 12345678", &["BE"]).unwrap().country(),
        Some("NL")
    );

    let italian = Phone::parse("0039 02 36618300", &["NL"]).unwrap();
    assert_eq!(italian.e164(), "+390236618300");
    assert_eq!(italian.country(), Some("IT"));
    assert_eq!(
        Phone::parse("011 39 02 36618300", &["US"]).unwrap().country(),
        Some("IT")
    );

    // A Canadian number isn't American, leniently either.
    assert_eq!(Phone::parse_lenient("6135550123", &["US"]), Err(Error::Invalid));
    assert!(!PhoneRule::new().country("US").lenient().passes("6135550123", None));
    assert!(!PhoneRule::new().country("BE").passes("0031 6 12345678", None));
}

#[test]
fn input_is_trimmed_and_tel_uris_read() {
    let phone = Phone::parse("  06 12345678\n", &["NL"]).unwrap();
    assert_eq!(phone.e164(), "+31612345678");

    let uri: Phone = "tel:+31-20-123-4567;ext=12".parse().unwrap();
    assert_eq!(uri.e164(), "+31201234567");
    assert_eq!(uri.extension(), Some("12"));
    assert_eq!(uri.rfc3966(), "tel:+31-20-123-4567;ext=12");
    assert_eq!(uri.rfc3966().parse::<Phone>().unwrap(), uri);

    let context: Phone = "tel:020-123-4567;phone-context=+31".parse().unwrap();
    assert_eq!(context.e164(), "+31201234567");
}

#[test]
fn errors_tell_a_missing_country_from_a_bad_number() {
    assert_eq!("+999123456".parse::<Phone>(), Err(Error::Invalid));
    assert_eq!(Phone::parse("12", &["US"]), Err(Error::Invalid));
    assert_eq!(Phone::parse("612345678", &[]), Err(Error::NoCountry));
}

#[test]
fn seventeen_digit_numbers_fail_instead_of_panicking() {
    // phonenumber holds national numbers below 2^56, so the next one up can't be held.
    let largest = Phone::parse_lenient("72057594037927935", &["JP"]).unwrap();
    assert_eq!(largest.e164(), "+8172057594037927935");
    assert_eq!(Phone::parse_lenient("72057594037927936", &["JP"]), Err(Error::Invalid));
    assert_eq!(Phone::parse_lenient("99999999999999999", &["JP"]), Err(Error::Invalid));
    assert_eq!(Phone::parse_lenient("72057594037927936", &["ID"]), Err(Error::Invalid));
    assert_eq!(Phone::parse_lenient("+6272057594037927936", &[]), Err(Error::Invalid));
}

#[test]
fn a_possible_number_with_a_shared_code_reads_back_in_its_country() {
    // +7 is Russia's and Kazakhstan's; only Kazakhstan has numbers of 5 or 6 digits.
    for national in ["12345", "123456"] {
        let phone = Phone::parse_lenient(national, &["KZ"]).unwrap();
        assert_eq!(phone.country(), Some("KZ"));

        let json = serde_json::to_string(&phone).unwrap();
        let read: Phone = serde_json::from_str(&json).unwrap();
        assert_eq!(read, phone);
        assert_eq!(read.country(), Some("KZ"));
    }

    // 7 digits is a local length in the US, which comes first for +1, on parse and on read.
    let short = Phone::parse_lenient("1234567", &["CA"]).unwrap();
    let read: Phone = serde_json::from_str(&serde_json::to_string(&short).unwrap()).unwrap();
    assert_eq!(short.country(), read.country());
    assert!(PhoneRule::new().country("CA").lenient().passes("1234567", None));
}

#[test]
fn extension_words_read_as_libphonenumber_reads_them() {
    for text in [
        "+31201234567 extension 12",
        "+31201234567 extensio\u{301}n 12",
        "+31201234567 extensión 12",
    ] {
        let phone: Phone = text.parse().unwrap();
        assert_eq!(phone.e164(), "+31201234567");
        assert_eq!(phone.extension(), Some("12"), "{text}");
    }
}

#[test]
fn a_carrier_code_is_kept() {
    for text in ["021 11 2345-6789", "55 021 11 2345-6789"] {
        let brazilian = Phone::parse(text, &["BR"]).unwrap();

        assert_eq!(brazilian.e164(), "+551123456789");
        assert_eq!(brazilian.national(), "0 21 (11) 2345-6789", "{text}");
        assert_eq!(brazilian.format_for_mobile_dialing("BR").unwrap(), "0211123456789");
    }
}

#[test]
fn digits_in_any_script_read_as_digits() {
    // A Devanagari zero before an ASCII one is still two zeros: 00 is the international prefix.
    assert!(Phone::parse("०0612345678", &["NL"]).is_err());

    for text in [
        "०६१२३४५६७८",
        "٠٦١٢٣٤٥٦٧٨",
        "۰۶۱۲۳۴۵۶۷۸",
        "０６１２３４５６７８",
        "০৬১২৩৪৫৬৭৮",
    ] {
        assert_eq!(Phone::parse(text, &["NL"]).unwrap().e164(), "+31612345678", "{text}");
    }
}

#[test]
fn a_tel_uri_needs_a_valid_phone_context() {
    assert_eq!(
        Phone::parse("tel:0201234567;phone-context=@!", &["NL"]),
        Err(Error::NotANumber)
    );
    assert_eq!(
        Phone::parse("tel:0201234567;phone-context=", &["NL"]),
        Err(Error::NotANumber)
    );
    assert_eq!(
        Phone::parse("tel:0201234567;phone-context=+", &["NL"]),
        Err(Error::NotANumber)
    );
    assert_eq!(
        Phone::parse("tel:0201234567;phone-context=example.com", &["NL"])
            .unwrap()
            .e164(),
        "+31201234567"
    );
}

#[test]
fn the_rule_wants_the_whole_field_to_be_a_number() {
    // Parsing pulls the number out of text, as libphonenumber does.
    assert_eq!(
        Phone::parse("invoice +31612345678", &[]).unwrap().e164(),
        "+31612345678"
    );
    assert_eq!(Phone::parse("+31612345678@@", &[]).unwrap().e164(), "+31612345678");

    let rule = PhoneRule::new();
    for prose in [
        "invoice +31612345678",
        "+31612345678@@",
        "+31612345678 ok",
        "call +1-800-FLOWERS",
    ] {
        assert!(!rule.passes(prose, None), "{prose}");
    }

    // Punctuation and vanity numbers read as the parser reads them.
    for number in [
        "+31 6\u{2010}12345678",
        "+31\u{3000}6\u{FF0D}12345678",
        "+1-800-FLOWERS",
        "+1 800 flowers",
    ] {
        assert!(Phone::parse(number, &[]).is_ok(), "{number}");
        assert!(rule.passes(number, None), "{number}");
    }
    assert_eq!(Phone::parse("+1-800-FLOWERS", &[]).unwrap().e164(), "+18003569377");
    assert!(rule.passes(" +31 (0)6-1234.5678 ", None));
    assert!(rule.passes("+31 20 123 4567 ext. 12", None));
    assert!(rule.passes("tel:+31-20-123-4567;ext=12", None));
    assert!(PhoneRule::new().country("NL").passes("020/123 4567", None));

    // Two digits alone are a number; validity is the parser's.
    assert!(PhoneRule::new().country("DE").lenient().passes("12", None));
    assert!(!PhoneRule::new().country("DE").lenient().passes("12 ok", None));

    let long = format!("+31612345678{}", " ".repeat(250));
    assert_eq!(Phone::parse(&long, &[]), Err(Error::NotANumber));
    assert!(!rule.passes(&long, None));
}

#[test]
fn mobile_dialing_is_empty_where_a_phone_cant_dial_the_number() {
    // Brazilian lines need a carrier code within Brazil.
    let brazilian = Phone::parse("(11) 2345-6789", &["BR"]).unwrap();
    assert_eq!(brazilian.format_for_mobile_dialing("BR").unwrap(), "");
    assert_eq!(brazilian.format_for_mobile_dialing("BE").unwrap(), "+551123456789");

    // A Kazakh VoIP number can't be dialed from abroad, and Russia's data rules +7.
    let kazakh: Phone = "+77511234567".parse().unwrap();
    assert_eq!(kazakh.country(), Some("KZ"));
    assert_eq!(kazakh.format_for_mobile_dialing("RU").unwrap(), "87511234567");
    assert_eq!(kazakh.format_for_mobile_dialing("KZ").unwrap(), "");
    assert_eq!(kazakh.format_for_mobile_dialing("BE").unwrap(), "");
}

#[test]
fn every_phone_reads_back_as_written() {
    let zero = Phone::parse_lenient("0012345678", &["AU"]).unwrap();
    assert_eq!(zero.e164(), "+61012345678");
    let read: Phone = serde_json::from_str(r#""+61012345678""#).unwrap();
    assert_eq!(read.e164(), "+61012345678");

    // Prefixes and lengths across countries with national prefixes 0, 8 and 1, shared calling
    // codes and significant leading zeros.
    let countries = [
        "AU", "NL", "BE", "DE", "GB", "JE", "IT", "VA", "RU", "KZ", "US", "CA", "BR", "AR", "MX", "JP", "ID", "FR",
        "LT", "BJ", "RW", "FI", "AX", "NO", "SJ", "IN", "CN", "HU", "CO", "NZ",
    ];
    let mut checked = 0;
    for country in countries {
        for prefix in ["", "0", "00", "8", "1", "06", "021", "90"] {
            for length in 1..=15 {
                let input = format!("{prefix}{}", &"234567891234567"[..length]);
                for phone in [
                    Phone::parse(&input, &[country]),
                    Phone::parse_lenient(&input, &[country]),
                ]
                .into_iter()
                .flatten()
                {
                    let json = serde_json::to_string(&phone).unwrap();
                    let read: Phone = serde_json::from_str(&json)
                        .unwrap_or_else(|error| panic!("{input} in {country}: {json} doesn't read back: {error}"));
                    assert_eq!(read.e164(), phone.e164(), "{input} in {country}");
                    assert_eq!(read.country(), phone.country(), "{input} in {country}");
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 1000, "only {checked} phones parsed");
}

#[test]
fn tel_uri_parameters_follow_rfc_3966() {
    for uri in [
        "tel:+31612345678;not a parameter",
        "tel:0201234567;phone-context=+31;phone-context=@!",
        "tel:0201234567;phone-context=+31;phone-context=+31",
        "tel:+31201234567;ext=12;ext=13",
        "tel:+31201234567;ext=",
        "tel:+31201234567;ext=1a",
        "tel:+31201234567;isub=1;isub=2",
        "tel:+31201234567;",
        "tel:;phone-context=+31612345678",
        "tel:+31201234567;foo=a b",
    ] {
        assert_eq!(Phone::parse(uri, &["NL"]), Err(Error::NotANumber), "{uri}");
        assert!(!PhoneRule::new().country("NL").passes(uri, None), "{uri}");
    }

    // Well-formed parameters the parser doesn't use are ignored.
    let phone = Phone::parse("tel:+31-20-123-4567;isub=12;foo=bar;flag", &[]).unwrap();
    assert_eq!(phone.e164(), "+31201234567");
    assert!(PhoneRule::new().passes("tel:+31-20-123-4567;isub=12;foo=bar;flag", None));

    // An extension after the phone context is kept.
    let after = Phone::parse("tel:020-123-4567;phone-context=+31;ext=12", &[]).unwrap();
    assert_eq!(after.e164(), "+31201234567");
    assert_eq!(after.extension(), Some("12"));
    let before = Phone::parse("tel:020-123-4567;ext=1-2;phone-context=+31", &[]).unwrap();
    assert_eq!(before.extension(), Some("12"));
}
