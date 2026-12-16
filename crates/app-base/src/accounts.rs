//! The other Microsoft accounts this app holds beside the account it was started for (ADR 0043).
//!
//! The process account (the default one, or the one `--account` names) is always loaded first.
//! Every other account is a named account slot (ADR 0030): its own data folder, sign-in browser
//! profile and port, opened in this process and shown in the same window. The list lives in the
//! process account's data folder, so a `--account` instance keeps its own list.
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use store::account::Account;

pub const ACCOUNTS_FILE: &str = "accounts.json";
/// Slot names the app picks for an added account: `account-2`, `account-3`, ...
const SLOT_PREFIX: &str = "account-";
const FIRST_SLOT: u32 = 2;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Accounts {
    /// The added accounts' slot names, in the order they were added.
    #[serde(default)]
    pub list: Vec<String>,
    /// The added account the window showed last; `None` is the process account.
    #[serde(default)]
    pub shown: Option<String>,
    /// Accounts signed out of: the next start removes their files, then forgets them.
    #[serde(default)]
    pub signing_out: Vec<String>,
}

impl Accounts {
    pub fn path(process: &Account) -> Option<PathBuf> {
        process
            .data_local_dir()
            .map(|folder| folder.join(ACCOUNTS_FILE))
    }

    /// A missing or unreadable file holds no other accounts. Names that are not valid account
    /// names, or that name the process account, are dropped.
    pub fn load(path: &Path, process: &Account) -> Accounts {
        let mut accounts: Accounts = std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let usable =
            |name: &String| Account::named(name).is_ok() && Some(name.as_str()) != process.name();
        accounts.list.retain(usable);
        let mut seen = std::collections::HashSet::new();
        accounts.list.retain(|name| seen.insert(name.clone()));
        accounts.signing_out.retain(usable);
        if accounts
            .shown
            .as_ref()
            .is_some_and(|shown| !accounts.list.contains(shown))
        {
            accounts.shown = None;
        }
        accounts
    }

    fn stage(&self, path: &Path) -> std::io::Result<tempfile::NamedTempFile> {
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent)?;
        if path.is_dir() {
            return Err(std::io::Error::other("account registry is a directory"));
        }
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer_pretty(&mut file, self).map_err(std::io::Error::other)?;
        file.as_file().sync_all()?;
        Ok(file)
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        self.stage(path)?.persist(path)?;
        Ok(())
    }

    /// A slot name for a new account: the first `account-<n>` that is neither listed, nor the
    /// process account, nor a folder already on disk (an account someone runs with `--account`).
    pub fn new_slot(&self, process: &Account, taken: impl Fn(&str) -> bool) -> String {
        (FIRST_SLOT..)
            .map(|number| format!("{SLOT_PREFIX}{number}"))
            .find(|name| {
                !self.list.contains(name)
                    && !self.signing_out.contains(name)
                    && Some(name.as_str()) != process.name()
                    && !taken(name)
            })
            .expect("a free slot name")
    }

    pub fn add(&mut self, name: &str) {
        if !self.list.iter().any(|known| known == name) {
            self.list.push(name.to_owned());
        }
        self.signing_out.retain(|known| known != name);
    }

    /// Drops the account from the list. With `sign_out` its files are removed on the next start.
    pub fn remove(&mut self, name: &str, sign_out: bool) {
        self.list.retain(|known| known != name);
        if self.shown.as_deref() == Some(name) {
            self.shown = None;
        }
        if sign_out && !self.signing_out.iter().any(|known| known == name) {
            self.signing_out.push(name.to_owned());
        }
    }

    /// Stage the list without changing the live file. The slot marker commits the sign-out.
    /// A failed restart needs no rollback write. Startup also checks markers on listed slots
    /// in case the process exits between the marker and the registry rename.
    pub fn sign_out(
        &mut self,
        path: &Path,
        name: &str,
        restart: impl FnOnce() -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        let mut next = self.clone();
        next.remove(name, true);
        let staged = next.stage(path)?;
        restart()?;
        *self = next;
        if let Err(error) = staged.persist(path) {
            crate::diagnostics::record(format!(
                "sign-out committed, registry update deferred: {error}"
            ));
        }
        Ok(())
    }

    pub fn show(&mut self, name: Option<&str>) {
        self.shown = name
            .filter(|name| self.list.iter().any(|known| known == name))
            .map(str::to_owned);
    }
}

/// Whether a data folder exists for `name`, so a new slot never takes over an account that
/// already runs or ran on its own with `--account`.
pub fn folder_exists(name: &str) -> bool {
    Account::named(name)
        .ok()
        .and_then(|account| account.data_local_dir())
        .is_some_and(|folder| folder.exists())
}

#[cfg(test)]
mod tests {
    use super::{Account, Accounts};

    #[test]
    fn a_new_slot_skips_listed_names_the_process_account_and_folders_on_disk() {
        let process = Account::named("account-3").unwrap();
        let mut accounts = Accounts::default();
        accounts.add("account-2");
        let slot = accounts.new_slot(&process, |name| name == "account-4");
        assert_eq!(slot, "account-5");
        assert_eq!(
            Accounts::default().new_slot(&Account::default(), |_| false),
            "account-2"
        );
    }

    #[test]
    fn removing_the_shown_account_shows_the_process_account_and_queues_its_sign_out() {
        let mut accounts = Accounts::default();
        accounts.add("account-2");
        accounts.add("account-2");
        accounts.show(Some("account-2"));
        assert_eq!(accounts.list, vec!["account-2"]);
        assert_eq!(accounts.shown.as_deref(), Some("account-2"));
        accounts.remove("account-2", true);
        assert!(accounts.list.is_empty() && accounts.shown.is_none());
        assert_eq!(accounts.signing_out, vec!["account-2"]);
        accounts.show(Some("account-9"));
        assert!(accounts.shown.is_none());
    }

    #[test]
    fn a_failed_sign_out_keeps_the_account_on_the_list() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(super::ACCOUNTS_FILE);
        let process = Account::default();
        let mut accounts = Accounts::default();
        accounts.add("account-2");
        accounts.show(Some("account-2"));
        accounts.save(&path).unwrap();
        let listed = accounts.clone();

        // The marker or the next process could not be made.
        let failed = accounts.sign_out(&path, "account-2", || {
            assert_eq!(Accounts::load(&path, &process), listed);
            Err(std::io::Error::other("spawn failed"))
        });
        assert!(failed.is_err());
        assert_eq!(accounts, listed);
        assert_eq!(Accounts::load(&path, &process), listed);

        // The list itself could not be saved: nothing restarts.
        let mut restarted = false;
        let unsaved = accounts.sign_out(folder.path(), "account-2", || {
            restarted = true;
            Ok(())
        });
        assert!(unsaved.is_err() && !restarted);
        assert_eq!(accounts, listed);

        accounts.sign_out(&path, "account-2", || Ok(())).unwrap();
        let reloaded = Accounts::load(&path, &process);
        assert!(reloaded.list.is_empty() && reloaded.shown.is_none());
        assert_eq!(reloaded.signing_out, vec!["account-2"]);
    }

    #[test]
    fn interrupted_registry_write_preserves_the_previous_file() {
        use std::io::Write;
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(super::ACCOUNTS_FILE);
        let mut original = Accounts::default();
        original.add("account-2");
        original.save(&path).unwrap();
        let mut staged = Accounts::default().stage(&path).unwrap();
        staged.write_all(b"partial").unwrap();
        drop(staged);
        assert_eq!(Accounts::load(&path, &Account::default()), original);
    }

    #[test]
    fn a_saved_list_loads_without_invalid_or_duplicate_names() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(super::ACCOUNTS_FILE);
        std::fs::write(
            &path,
            r#"{"list":["account-2","Bad Name","account-2","work"],"shown":"Bad Name"}"#,
        )
        .unwrap();
        let process = Account::named("work").unwrap();
        let accounts = Accounts::load(&path, &process);
        assert_eq!(accounts.list, vec!["account-2"]);
        assert!(accounts.shown.is_none());
        assert_eq!(
            Accounts::load(&folder.path().join("missing"), &process),
            Accounts::default()
        );
        accounts.save(&path).unwrap();
        assert_eq!(Accounts::load(&path, &process), accounts);
    }
}
