//! The files that usually hold secrets, by their names alone: those of programs
//! that keep passwords, tokens and keys in a file of their own. What stands in a
//! file is not looked at, so one that has a password among other things is not
//! found.

use std::path::Path;

/// Names of files.
const NAMES: &[&str] = &[
    ".envrc",
    ".netrc",
    "_netrc",
    ".npmrc",
    ".yarnrc.yml",
    ".pypirc",
    ".s3cfg",
    "rclone.conf",
    "auth.json",
    "service-account.json",
    "service_account.json",
    "local.settings.json",
    "vault.yml",
    "vault.yaml",
    ".pgpass",
    "pgpass.conf",
    ".my.cnf",
    ".htpasswd",
    ".git-credentials",
    ".dockercfg",
    ".terraformrc",
    "terraform.rc",
    ".vault-token",
    ".vault_pass",
    "kubeconfig",
    "wp-config.php",
];

/// The endings of keys, of stores of keys, and of what Terraform knows of the
/// systems that it sets up.
const ENDINGS: &[&str] = &[
    "pem", "key", "ppk", "pfx", "p12", "p8", "jks", "keystore", "kdbx", "gpg", "asc", "ovpn",
    "tfvars", "tfstate",
];

/// Words between the points and the dashes of a name, whose last part is the ending of a
/// file with values.
const STEMS: &[&str] = &[
    "secret",
    "secrets",
    "credential",
    "credentials",
    "password",
    "passwords",
    "passwd",
];
const VALUES: &[&str] = &[
    "",
    "json",
    "yml",
    "yaml",
    "toml",
    "ini",
    "cfg",
    "conf",
    "xml",
    "properties",
    "txt",
    "enc",
];

/// How the names of the keys of SSH begin; the ones that end with `.pub` are for
/// others.
const KEYS: &[&str] = &["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"];

/// Folders whose files are keys and what programs log in with.
const FOLDERS: &[&str] = &[
    ".ssh", ".aws", ".azure", ".gnupg", ".kube", ".docker", ".git", ".m2", "gcloud",
];

/// What stands behind `.env.` in a file that shows which values there are.
const EXAMPLES: &[&str] = &[
    "example", "sample", "template", "dist", "defaults", "schema",
];

/// Whether files called like the one at `path` usually hold secrets.
pub(crate) fn holds_secrets(path: &Path) -> bool {
    let lower = |name: &std::ffi::OsStr| name.to_string_lossy().to_lowercase();
    let Some(name) = path.file_name().map(lower) else {
        return false;
    };
    let mut folders = path.parent().into_iter().flat_map(Path::components);
    if folders.any(|folder| FOLDERS.contains(&&*lower(folder.as_os_str()))) {
        return true;
    }
    if name == ".env" {
        return true;
    }
    let is_between = |sign: char| matches!(sign, '.' | '-' | '_');
    let rest = name.strip_prefix(".env");
    if let Some(rest) = rest.filter(|rest| rest.starts_with(is_between)) {
        return !rest.split(is_between).any(|part| EXAMPLES.contains(&part));
    }
    // The sign-ins of the command line of GitHub.
    let folder = path.parent().and_then(Path::file_name).map(lower);
    if name == "hosts.yml" && folder.as_deref() == Some("gh") {
        return true;
    }
    // A name that begins with a point and has no other one has no ending.
    let bare = name.trim_start_matches('.');
    let (stem, ending) = bare.rsplit_once('.').unwrap_or((bare, ""));
    let is_key = ending != "pub" && KEYS.iter().any(|key| name.starts_with(key));
    let has_values =
        VALUES.contains(&ending) && stem.split(is_between).any(|part| STEMS.contains(&part));
    is_key
        || has_values
        || NAMES.contains(&&*name)
        || ending == "env"
        || ENDINGS.contains(&ending)
        || name.ends_with(".tfstate.backup")
}

#[cfg(test)]
mod tests {
    use super::holds_secrets;
    use std::path::Path;

    #[test]
    fn files_that_usually_hold_secrets_are_known_by_their_names() {
        for name in [
            "app/.env",
            "app/.env.local",
            "app/.ENV.production",
            "app/prod.env",
            ".envrc",
            "home/.ssh/config",
            "home/.aws/credentials",
            "home/.kube/config",
            "id_ed25519",
            "keys/id_ed25519_work",
            "id_rsa.old",
            "secrets.prod.yaml",
            "prod.secrets.yaml",
            ".secrets",
            "home/.credentials.json",
            "credentials.tfrc.json",
            "app/.git/config",
            "tls/server.key",
            "tls/server.PEM",
            "infra/main.tfvars",
            "infra/terraform.tfstate.backup",
            "secrets.yaml",
            "config/credentials",
            "config/credentials.yml",
            ".npmrc",
            "blog/wp-config.php",
            ".env-prod",
            ".env_prod",
            "client_secret_123.json",
            "service-account.json",
            "app/auth.json",
            ".yarnrc.yml",
            "local.settings.json",
            ".s3cfg",
            "rclone.conf",
            "home/.config/gh/hosts.yml",
            "home/.m2/settings.xml",
            "home/.config/gcloud/access_tokens.db",
            "group_vars/vault.yml",
            "passwords.txt",
        ] {
            assert!(holds_secrets(Path::new(name)), "{name}");
        }
        for name in [
            "app/.env.example",
            "app/.env.production.sample",
            "app/.env-example",
            "app/.environment",
            "ansible/hosts.yml",
            "src/password-field.ts",
            "design-tokens.json",
            "src/env.rs",
            "src/environment.ts",
            "src/secrets.rs",
            "src/secrets.test.ts",
            "src/credentials.py",
            "docs/secret-santa.md",
            "id_ed25519.pub",
            "src/key.rs",
            "keys.json",
            "home/ssh/config",
            "main.tf",
            ".gitignore",
            "",
        ] {
            assert!(!holds_secrets(Path::new(name)), "{name}");
        }
    }
}
