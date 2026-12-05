use std::env;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::sync::atomic::{AtomicUsize, Ordering};

use vault::{ChangeLogEpoch, Vault, VaultError, VaultId};

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        static NEXT_DIRECTORY: AtomicUsize = AtomicUsize::new(0);

        loop {
            let number = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
            let path = env::temp_dir().join(format!("vault-eval-{}-{number}", process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create eval directory {path:?}: {error}"),
            }
        }
    }

    fn create_subdirectory(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir(&path).expect("create vault directory");
        path
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn close_with_identity(vault: Vault) -> (VaultId, ChangeLogEpoch) {
    (vault.id().clone(), vault.change_log_epoch().clone())
}

#[test]
fn test_vlt_001_identity_survives_reopening() {
    const REOPEN_FIXTURE: &str = "VAULT_EVAL_REOPEN_FIXTURE";

    if let Some(fixture) = env::var_os(REOPEN_FIXTURE) {
        let fixture = PathBuf::from(fixture);
        let vault = Vault::open(&fixture.join("first")).expect("open the vault in a fresh process");
        assert_eq!(
            vault.id().as_str(),
            fs::read_to_string(fixture.join("expected-id")).expect("read initializer's vault ID"),
        );
        assert_eq!(
            vault.change_log_epoch().as_str(),
            fs::read_to_string(fixture.join("expected-epoch")).expect("read initializer's epoch"),
        );
        return;
    }

    let root = TestDirectory::new();
    let first = root.create_subdirectory("first");
    let second = root.create_subdirectory("second");

    let first_identity =
        close_with_identity(Vault::initialize(&first).expect("initialize first vault"));
    assert_eq!(
        close_with_identity(Vault::open(&first).expect("reopen first vault")),
        first_identity,
    );

    let second_identity =
        close_with_identity(Vault::initialize(&second).expect("initialize second vault"));
    assert_ne!(first_identity.0, second_identity.0, "vault IDs must differ");
    assert_ne!(first_identity.1, second_identity.1, "epochs must differ");
    assert_eq!(
        close_with_identity(Vault::open(&second).expect("reopen second vault")),
        second_identity,
    );
    assert_eq!(
        close_with_identity(
            Vault::open(&first).expect("reopen first vault after initializing second")
        ),
        first_identity,
    );

    fs::write(root.0.join("expected-id"), first_identity.0.as_str())
        .expect("save expected vault ID");
    fs::write(root.0.join("expected-epoch"), first_identity.1.as_str())
        .expect("save expected epoch");
    let child = Command::new(env::current_exe().expect("locate eval executable"))
        .args(["--exact", "test_vlt_001_identity_survives_reopening"])
        .current_dir(&second)
        .env(REOPEN_FIXTURE, &root.0)
        .output()
        .expect("start an independent process");
    assert!(
        child.status.success(),
        "fresh process failed to reopen first vault ({}):\n{}{}",
        child.status,
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr),
    );
}

#[test]
fn test_vlt_002_open_uses_the_supplied_directory() {
    let root = TestDirectory::new();
    let first = root.create_subdirectory("first");
    let second = root.create_subdirectory("second");
    let empty = root.create_subdirectory("empty");

    let first_identity =
        close_with_identity(Vault::initialize(&first).expect("initialize first vault"));
    let second_identity =
        close_with_identity(Vault::initialize(&second).expect("initialize competing vault"));
    assert_ne!(
        first_identity, second_identity,
        "the vaults must be distinguishable"
    );
    assert_eq!(
        close_with_identity(Vault::open(&first).expect("open first while second is most recent")),
        first_identity,
    );
    assert_eq!(
        close_with_identity(Vault::open(&second).expect("open competing vault")),
        second_identity,
    );

    assert_missing_vault(&empty);

    assert_eq!(
        close_with_identity(Vault::open(&first).expect("open first after missing vault")),
        first_identity,
    );
    assert_eq!(
        close_with_identity(Vault::open(&second).expect("open second after missing vault")),
        second_identity,
    );
}

#[test]
fn test_vlt_002_missing_vault_stays_uninitialized() {
    let root = TestDirectory::new();
    let empty = root.create_subdirectory("empty");
    let absent = root.0.join("absent");

    for directory in [&empty, &absent] {
        assert_missing_vault(directory);
        assert_missing_vault(directory);
    }
}

fn assert_missing_vault(directory: &Path) {
    let error = Vault::open(directory).expect_err("opening an uninitialized vault must fail");
    assert!(
        matches!(error, VaultError::MissingVault),
        "expected a missing-vault error for {directory:?}, got {error:?}",
    );
}
