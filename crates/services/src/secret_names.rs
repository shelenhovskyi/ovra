//! File names that usually hold a secret (ADR 0019): what always asks.

/// File names that usually hold secrets, compared in lower case; a name
/// ending in `*` matches by its start.
pub const SECRET_NAMES: [&str; 30] = [
    ".env*",
    "*.env",
    "*.pem",
    "*.key",
    "*.p12",
    "*.pfx",
    "*.tfvars",
    "*.tfstate",
    "id_rsa*",
    "id_ed25519*",
    "id_ecdsa*",
    ".npmrc",
    ".netrc",
    ".pgpass",
    ".git-credentials",
    "credentials*",
    "service-account*",
    "kubeconfig*",
    "secrets.*",
    // Agent and command-line logins: Claude's, Codex's, gcloud's, gh's.
    ".credentials*",
    "auth.json",
    "application_default_credentials*",
    "hosts.yml",
    ".pypirc",
    ".vault-token",
    "id_dsa*",
    "*.ppk",
    "*.kdbx",
    "*.jks",
    "*.keystore",
];

/// Folder names whose files usually are secrets, compared in lower case.
pub const SECRET_FOLDERS: [&str; 11] = [
    "secrets",
    ".ssh",
    ".aws",
    ".kube",
    ".docker",
    ".gnupg",
    ".claude",
    ".codex",
    ".gemini",
    "gcloud",
    ".password-store",
];

/// Whether `path` (`/` separators) names a file that usually holds a
/// secret, or one in a folder of such files: what always asks (ADR 0019).
pub fn names_secret(path: &str) -> bool {
    let names: Vec<String> = path.split('/').map(str::to_lowercase).collect();
    let Some((file, folders)) = names.split_last() else {
        return false;
    };
    // A template of one (`.env.example`) holds no secret.
    let template = file.starts_with(".env")
        && [".example", ".sample", ".template", ".dist"]
            .iter()
            .any(|t| file.ends_with(t));
    let secret_name = !template
        && SECRET_NAMES.iter().any(|pattern| {
            if let Some(start) = pattern.strip_suffix('*') {
                file.starts_with(start)
            } else if let Some(end) = pattern.strip_prefix('*') {
                file.ends_with(end)
            } else {
                file == pattern
            }
        });
    let in_secrets = names
        .iter()
        .take(folders.len() + 1)
        .any(|n| SECRET_FOLDERS.contains(&n.as_str()));
    secret_name || in_secrets || git_config(folders, file)
}

/// Whether `file` in `folders` is a repository's `.git/config`, where a
/// remote's URL may hold a token.
pub fn git_config<S: AsRef<str>>(folders: &[S], file: &str) -> bool {
    folders.last().is_some_and(|f| f.as_ref() == ".git") && file == "config"
}
