//! Full access's command check on any text: it never panics or hangs, and
//! harmless work before a command never turns an ask into a run.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ovra_core::fuzzing::full_access_asks;

fuzz_target!(|data: &[u8]| {
    let Ok(command) = std::str::from_utf8(data) else {
        return;
    };
    if full_access_asks(command) {
        let after = format!("true; {command}");
        assert!(full_access_asks(&after), "runs: {after:?}");
    }
});
