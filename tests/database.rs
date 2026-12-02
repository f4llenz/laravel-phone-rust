//! `Phone` as a model column, written and read back through SQLite.
#![cfg(feature = "database")]
#![allow(missing_docs)]

use laravel::Application;
use laravel::config::Env;
use laravel::config::database::ConnectionConfig;
use laravel::model::{create, model};
use laravel::time::Timestamp;
use laravel_phone::Phone;

#[model]
pub struct Contact {
    pub id: i64,
    pub phone: Option<Phone>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[laravel::test]
async fn a_phone_column_holds_e164_text() -> laravel::Result<()> {
    let path = std::env::temp_dir().join(format!("laravel-phone-{}.db", std::process::id()));
    let url = format!("sqlite://{}?mode=rwc", path.display());
    let app = Application::configure()
        .replace_env(Env::from_iter([
            ("APP_KEY", "01234567890123456789012345678901"),
            ("APP_ENV", "testing"),
        ]))
        .with_config(move |config, _| {
            config
                .database
                .connections
                .insert("sqlite".into(), ConnectionConfig::new(url.as_str()));
            config.database.default = "sqlite".into();
        })
        .create();

    let result = app
        .scope(async || -> laravel::Result<()> {
            laravel::db::default_connection()?
                .query("CREATE TABLE contacts (id INTEGER PRIMARY KEY, phone TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL)")
                .statement()
                .await?;

            let typed = Phone::parse("06 1234 5678", &["NL"]).unwrap();
            create!(Contact { phone: typed.clone() }).await?;
            create!(Contact { phone: None::<Phone> }).await?;

            let stored: Vec<Option<String>> = laravel::db::default_connection()?
                .query("SELECT phone FROM contacts ORDER BY id")
                .select_as()
                .await?;
            assert_eq!(stored, [Some("+31612345678".to_string()), None]);

            let contacts = Contact::query().order_by(Contact::id).get().await?;
            assert_eq!(contacts[0].phone.as_ref(), Some(&typed));
            assert_eq!(contacts[1].phone, None);

            // A phone parsed leniently reads back.
            let lenient = Phone::parse_lenient("12345678", &["AU"]).unwrap();
            create!(Contact { phone: lenient.clone() }).await?;
            let contacts = Contact::query().order_by(Contact::id).get().await?;
            assert_eq!(contacts[2].phone.as_ref(), Some(&lenient));

            // So does one whose calling code another country shares.
            let kazakh = Phone::parse_lenient("12345", &["KZ"]).unwrap();
            create!(Contact { phone: kazakh.clone() }).await?;
            let contacts = Contact::query().order_by(Contact::id).get().await?;
            assert_eq!(contacts[3].phone.as_ref(), Some(&kazakh));
            assert_eq!(contacts[3].phone.as_ref().and_then(Phone::country), Some("KZ"));

            // A leading zero that's part of the number isn't stripped again on the way back.
            let zero = Phone::parse_lenient("0012345678", &["AU"]).unwrap();
            assert_eq!(zero.e164(), "+61012345678");
            create!(Contact { phone: zero.clone() }).await?;
            let contacts = Contact::query().order_by(Contact::id).get().await?;
            assert_eq!(contacts[4].phone.as_ref().map(Phone::e164).as_deref(), Some("+61012345678"));

            // Text that isn't an international number fails the read instead of panicking.
            laravel::db::default_connection()?
                .query("UPDATE contacts SET phone = '0612345678' WHERE id = 1")
                .statement()
                .await?;
            assert!(Contact::query().get().await.is_err());

            Ok(())
        })
        .await;

    let _ = std::fs::remove_file(&path);
    result
}
