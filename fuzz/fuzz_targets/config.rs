#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    if let Ok(config) = config::Config::parse(text) {
        assert!(config.validate().is_ok());
    }
});
