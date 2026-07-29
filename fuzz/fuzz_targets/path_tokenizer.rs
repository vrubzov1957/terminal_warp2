#![no_main]
use libfuzzer_sys::fuzz_target;
use nexus_intelligence::token_at_cursor;

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        for cursor in 0..=text.len() {
            let _ = token_at_cursor(text, cursor);
        }
    }
});

