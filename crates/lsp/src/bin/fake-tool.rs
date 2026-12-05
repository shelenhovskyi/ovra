//! A stand-in formatter or linter for tests (feature `fake-server`). It
//! writes its process id to `pid` in its working folder and 1 MiB to
//! stderr, then does what its first argument says: `echo` writes its
//! stdin to stdout, `flood` writes to stdout without end, anything else
//! waits until it is killed.

use std::io::{Read, Write};

fn main() -> std::io::Result<()> {
    // Renamed into place, so a reader never sees half of it.
    std::fs::write("pid.part", std::process::id().to_string())?;
    std::fs::rename("pid.part", "pid")?;
    std::io::stderr().write_all(&vec![b'e'; 1 << 20])?;
    match std::env::args().nth(1).as_deref() {
        Some("echo") => {
            let mut input = Vec::new();
            std::io::stdin().read_to_end(&mut input)?;
            std::io::stdout().write_all(&input)
        }
        Some("flood") => {
            let chunk = vec![b'x'; 1 << 16];
            let mut out = std::io::stdout().lock();
            loop {
                out.write_all(&chunk)?;
            }
        }
        _ => loop {
            std::thread::park();
        },
    }
}
