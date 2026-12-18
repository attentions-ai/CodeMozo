use std::env;

pub fn tide_hour() -> Option<String> {
    std::env::var("TIDE_HOUR").ok()  // => setting .env::TIDE_HOUR
}

pub fn tide_name() -> Option<String> {
    env::var("TIDE_NAME").ok()  // => setting .env::TIDE_NAME
}

pub fn tide_mode() -> &'static str {
    env!("TIDE_MODE")  // => setting .env::TIDE_MODE
}

pub fn tide_unset() -> Option<String> {
    env::var("TIDE_UNSET").ok()
}
