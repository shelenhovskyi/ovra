//! The script worker on its own, for this crate's tests.

fn main() {
    ovra_code_mode::worker_if_asked();
    eprintln!("usage: ovra-code-worker {}", ovra_code_mode::WORKER_FLAG);
    std::process::exit(2);
}
