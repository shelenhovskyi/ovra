use super::*;
use crate::ext::LintOutput;

#[test]
fn ovra_s_own_extension_reads_and_serves_the_common_languages() {
    let m = builtin();
    assert_eq!(m.id, BUILTIN);
    let languages: Vec<&str> = m.languages.iter().map(|l| l.language.as_str()).collect();
    assert_eq!(
        languages,
        [
            "rust",
            "typescript",
            "python",
            "python",
            "json",
            "css",
            "go",
            "c",
            "cpp"
        ]
    );
    let formatters: Vec<&str> = m.formatters.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        formatters,
        [
            "Prettier",
            "Ruff",
            "Black",
            "rustfmt",
            "gofmt",
            "clang-format",
            "shfmt"
        ]
    );
    assert_eq!(m.linters.len(), 1);
    assert_eq!(m.linters[0].output, LintOutput::Sarif);
}
