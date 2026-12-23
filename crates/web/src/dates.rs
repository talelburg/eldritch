//! Stored times, worded in the browser's locale and time zone. They ask the
//! browser, so they run only there.

use js_sys::Date;
use leptos::wasm_bindgen::JsValue;

/// `millis` since the Unix epoch, as a date and time.
#[must_use]
pub fn local_time(millis: i64) -> String {
    date(millis)
        .to_locale_string("default", &JsValue::UNDEFINED)
        .into()
}

/// `millis` since the Unix epoch, as a date.
#[must_use]
pub fn local_date(millis: i64) -> String {
    date(millis)
        .to_locale_date_string("default", &JsValue::UNDEFINED)
        .into()
}

fn date(millis: i64) -> Date {
    #[expect(
        clippy::cast_precision_loss,
        reason = "millis since the epoch stay well inside f64's exact integers"
    )]
    Date::new(&JsValue::from_f64(millis as f64))
}
