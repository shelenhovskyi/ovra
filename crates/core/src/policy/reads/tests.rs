use std::path::Path;

use super::only_reads;

const WORK: &str = "/work/app";

fn reads(command: &str) -> bool {
    only_reads(Path::new(WORK), command)
}

#[test]
fn reading_commands_in_the_work_dir_are_reads() {
    for command in [
        "ls -la",
        "cat README.md",
        "head -40 src/main.rs",
        "grep -rn \"musicVideoBench\" --include=*.swift . | head",
        // The owner's command (2026-12-01).
        "cd \"$PWD\"; sed -n 355,395p Makefile; grep -n \"musicvideo\\|musicVideo\\|def bench\" tool/app.py | head -40; grep -rn \"musicVideoBench\" --include=*.swift . | head",
        "sed -n '$p' notes.md",
        "sed 10q log.txt",
        "find src -name '*.rs' | wc -l",
        "cat src/*.rs",
        "git status && git log --oneline -5",
        "git --no-pager diff HEAD~1",
        "rg -n todo src 2>/dev/null",
        "grep x a.txt 2>&1 | sort -u",
        "cat /work/app/src/lib.rs",
        "cd .; ls src",
        "head -n 5 a.txt; tail -20 b.txt",
        "git log --oneline -5 -- src",
        "find . -name '*.rs' -type f -maxdepth 2",
        "echo 'a $HOME b'",
        "tail -n 20 build.log || true",
    ] {
        assert!(reads(command), "{command}");
    }
}

#[test]
fn anything_that_writes_runs_or_reaches_out_is_not() {
    for command in [
        "",
        "rm -rf src",
        // Folder diffs print files no path names.
        "diff -rN . src",
        "diff -N . src",
        "diff a.rs b.rs",
        "git diff . src",
        "git diff a -- b",
        "git diff -- a b",
        "git diff --no-index src .",
        "git diff --no-i src .",
        "cat a > b",
        "cat a >> b",
        "cat < /etc/passwd",
        "ls &",
        "cat $(echo x)",
        "cat `echo x`",
        "cat \"$HOME/.ssh/id_rsa\"",
        "cat $HOME/x",
        "cat ~/.ssh/id_rsa",
        "cat /etc/passwd",
        "cat ../other/secret",
        "cat src/../../x",
        "cat /work/*/x",
        "grep -f/etc/passwd x",
        "grep --file=/etc/passwd x",
        "/tmp/cat x",
        "./cat x",
        "cd",
        "cd src; cat x",
        "cd -L && cat .ssh/id_rsa",
        "cd -- && cat .config/gh/hosts.yml",
        "cd -",
        // Shortened long options and option groups (independent review).
        "sort --compress-prog=sh -S 1 -T . data.txt",
        "git grep --open-files=sh -l foo",
        "git grep -lOsh foo",
        "echo x | sort --out=build.sh",
        "sort -ro Makefile in.txt",
        "tree -ao out.txt",
        "file -bC -m x",
        "sort --files0-from=list.txt",
        "wc --files0-from=-",
        "find . -files0-from x",
        "find -L . -name x",
        "git diff --ou=x",
        "git log --ext",
        "cat .gi?/config",
        "cat .cl*/.cred*",
        "ls .?/",
        "cat .*/x",
        "uniq a b",
        "tail -f log",
        "git blame -S/home/u/.ssh/id_rsa a.txt",
        "git grep -f/home/u/x foo",
        "cat */config",
        "cd /",
        "cd ..",
        "find . -exec rm {} ;",
        "find . -delete",
        "find . -fprint out",
        "sed -i s/a/b/ x",
        "sed s/a/b/w\\ out x",
        "sed -n 1,5p;w x",
        "sed -n '1e date' x",
        "sort -o out in",
        "sort --output=out in",
        "tree -o out",
        "file -C -m x",
        "rg --pre ./run x",
        "rg -z x",
        "git push",
        "git -c core.pager=sh log",
        "git diff --output=x",
        "git grep -Oless x",
        "git help log",
        "git diff --ext-diff",
        "cat .git/config",
        "cat .claude/settings.json",
        "ls (x)",
        "echo {a,b}",
        "FOO=1 cat x",
        "cat x # comment",
        "cat 'unterminated",
        "python3 -c 'print(1)'",
        "awk '{system(\"x\")}' f",
        "cat C:/x",
        "cat \\\\server\\share",
    ] {
        assert!(!reads(command), "{command}");
    }
}
