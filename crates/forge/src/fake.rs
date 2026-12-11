//! A fake `gh` or `glab` for the forge's tests: a script in its own folder
//! that records each call and answers what the test wrote for it.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use crate::GhForge;
use crate::run::Programs;

pub(crate) fn ok<T, E: std::fmt::Debug>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|e| panic!("{e:?}"))
}

/// The script appends its arguments (one per line, then `--`) to `argv`,
/// writes its stdin to `stdin` and its environment to `env`, prints
/// `version` for `--version` and otherwise `out.<n>` for its n-th call
/// (counted from 1, `--version` included), else `out`; it writes
/// `err.<n>` to stderr and exits with the code in `code.<n>`, else `code`,
/// else 0.
pub(crate) struct FakeCli {
    dir: tempfile::TempDir,
    name: &'static str,
}

/// The fake `gh` most tests use.
pub(crate) type FakeGh = FakeCli;

impl FakeCli {
    /// A fake `gh` that prints `out`.
    pub(crate) fn new(out: &str) -> Self {
        Self::named("gh", out, "gh version 2.60.0 (2024-10-14)\n")
    }

    /// A fake `glab` that prints `out`.
    pub(crate) fn glab(out: &str) -> Self {
        Self::named("glab", out, "glab 1.48.0 (2024-10-30)\n")
    }

    fn named(name: &'static str, out: &str, version: &str) -> Self {
        let dir = ok(tempfile::tempdir());
        let script = "#!/bin/sh\nd=$(dirname \"$0\")\n\
            n=$(( $(cat \"$d/n\" 2>/dev/null || echo 0) + 1 ))\necho $n > \"$d/n\"\n\
            printf '%s\\n' \"$@\" -- >> \"$d/argv\"\ncat > \"$d/stdin\"\nenv > \"$d/env\"\n\
            if [ \"$1\" = --version ]; then cat \"$d/version\"\n\
            elif [ -f \"$d/out.$n\" ]; then cat \"$d/out.$n\"; else cat \"$d/out\"; fi\n\
            [ -f \"$d/err.$n\" ] && cat \"$d/err.$n\" >&2\n\
            exit $(cat \"$d/code.$n\" 2>/dev/null || cat \"$d/code\" 2>/dev/null || echo 0)\n";
        let fake = Self { dir, name };
        fake.write(name, script);
        ok(std::fs::set_permissions(
            fake.program(),
            std::fs::Permissions::from_mode(0o755),
        ));
        fake.write("out", out);
        fake.write("version", version);
        fake
    }

    pub(crate) fn write(&self, name: &str, text: &str) {
        ok(std::fs::write(self.dir.path().join(name), text));
    }

    /// The `n`-th call (from 1) prints `out` and exits with `code`.
    pub(crate) fn answer(&self, n: usize, out: &str, code: i32) {
        self.write(&format!("out.{n}"), out);
        self.write(&format!("code.{n}"), &code.to_string());
    }

    /// The `n`-th call (from 1) fails with `err` on stderr.
    pub(crate) fn fail(&self, n: usize, err: &str) {
        self.answer(n, "", 1);
        self.write(&format!("err.{n}"), err);
    }

    pub(crate) fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.path().join(name)).unwrap_or_default()
    }

    pub(crate) fn program(&self) -> PathBuf {
        self.dir.path().join(self.name)
    }

    /// Each call's arguments.
    pub(crate) fn calls(&self) -> Vec<Vec<String>> {
        let argv = self.read("argv");
        let mut calls = vec![vec![]];
        for line in argv.lines() {
            if line == "--" {
                calls.push(vec![]);
            } else if let Some(call) = calls.last_mut() {
                call.push(line.to_owned());
            }
        }
        calls.pop();
        assert!(!argv.contains("--show-token"));
        calls
    }

    /// A forge with this program (and git when `git`).
    pub(crate) fn forge(&self, git: bool) -> GhForge {
        let git = git.then(|| PathBuf::from("git"));
        let mut programs = Programs {
            git,
            ..Programs::default()
        };
        match self.name {
            "glab" => programs.glab = Some(self.program()),
            _ => programs.gh = Some(self.program()),
        }
        GhForge::with(programs)
    }
}
