//! `PhoneRule` validating requests in a Laravel for Rust application.

use laravel::Application;
use laravel::config::Env;
use laravel::testing::MakesHttpRequests;
use laravel::validation::{Valid, Validate};
use laravel_phone::{Phone, PhoneRule};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, Validate)]
#[validate(anyone)]
struct Contact {
    #[validate(required, PhoneRule::new().country("NL").mobile())]
    phone: String,
}

#[derive(Deserialize, Validate)]
struct Line {
    #[validate(required, PhoneRule::new())]
    number: String,
}

#[derive(Deserialize, Validate)]
#[validate(anyone)]
struct Team {
    #[validate(required)]
    lines: Vec<Line>,
}

#[derive(Deserialize, Validate)]
#[validate(anyone)]
struct Shipment {
    #[validate(required, PhoneRule::new().country_field("address.country"))]
    phone: String,
}

async fn contact(Valid(contact): Valid<Contact>) -> String {
    Phone::parse(&contact.phone, &["NL"]).map_or_else(|_| String::new(), |phone| phone.e164())
}

async fn shipment(Valid(shipment): Valid<Shipment>) -> String {
    shipment.phone
}

async fn team(Valid(team): Valid<Team>) -> String {
    team.lines.len().to_string()
}

fn app() -> Application {
    Application::configure()
        .replace_env(Env::from_iter([
            ("APP_KEY", "01234567890123456789012345678901"),
            ("APP_ENV", "testing"),
            ("SESSION_DRIVER", "memory"),
        ]))
        .with_routing(|routing, _| {
            routing.api(|route| {
                route.post("/contact", contact);
                route.post("/team", team);
                route.post("/shipment", shipment);
            });
        })
        .create()
}

#[laravel::test]
async fn valid_numbers_pass_and_others_get_the_message() {
    let app = app();

    let response = app.post("/api/contact").json(json!({ "phone": "06 12345678" })).await;
    assert_eq!(response.text(), "+31612345678");

    let response = app.post("/api/contact").json(json!({ "phone": "020 123 4567" })).await;
    response.assert_status(422);
    assert_eq!(
        response.json()["errors"]["phone"][0],
        "The phone field must be a valid phone number."
    );
}

#[laravel::test]
async fn the_country_field_next_to_the_phone_counts() {
    let app = app();

    let response = app
        .post("/api/contact")
        .json(json!({ "phone": "0470 12 34 56", "phone_country": "be" }))
        .await;
    response.assert_status(200);

    // A list in the country field fails the field instead of the request.
    let response = app
        .post("/api/contact")
        .json(json!({ "phone": "0470 12 34 56", "phone_country": ["BE"] }))
        .await;
    response.assert_status(422);

    // A number sent as a JSON number isn't text, so it fails.
    let response = app.post("/api/contact").json(json!({ "phone": 612_345_678 })).await;
    response.assert_status(422);
}

#[laravel::test]
async fn a_named_country_field_replaces_the_one_next_to_the_phone() {
    let app = app();

    let response = app
        .post("/api/shipment")
        .json(json!({ "phone": "0470 12 34 56", "address": { "country": "BE" } }))
        .await;
    response.assert_status(200);

    let response = app
        .post("/api/shipment")
        .json(json!({ "phone": "0470 12 34 56", "phone_country": "BE" }))
        .await;
    response.assert_status(422);
}

#[laravel::test]
async fn numbers_in_lists_read_their_own_country_field() {
    let app = app();

    let response = app
        .post("/api/team")
        .json(json!({ "lines": [
            { "number": "+31 6 12345678" },
            { "number": "0470 12 34 56", "number_country": "BE" },
        ] }))
        .await;
    assert_eq!(response.text(), "2");

    let response = app
        .post("/api/team")
        .json(json!({ "lines": [{ "number": "0470 12 34 56" }] }))
        .await;
    response.assert_status(422);
}
