use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{self, Command};

use serde_json::Value;
use vault::{Mode, Vault};

fn scenario(name: &str, directory: Option<&Path>) -> Vec<u8> {
    let mut command = Command::new("python3");
    command.args([
        "-IB",
        "tests/support/retrieval.py",
        env!("CARGO_BIN_EXE_context-vault"),
        name,
    ]);
    if let Some(directory) = directory {
        command.arg(directory);
    }
    let output = command.output().expect("start the CLI retrieval scenario");
    assert!(
        output.status.success(),
        "{name}\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    output.stdout
}

#[test]
fn test_app_007_discovers_and_runs_vault_local_procedure_revisions() {
    scenario("catalog", None);
}

#[test]
fn test_app_007_intersects_caller_authority_with_the_saved_ceiling() {
    scenario("authority", None);
}

#[test]
fn test_app_007_bounds_virtual_reads_and_rejects_traversal_and_foreign_ids() {
    scenario("isolation", None);
}

#[test]
fn test_app_007_executes_the_supplied_guests_through_production_services() {
    scenario("examples", None);
}

#[test]
fn test_app_008_compares_historical_reads_and_saves_the_support_draft() {
    let directory = TestDirectory::new();
    let output = scenario("compare", Some(&directory.0));
    let comparison: Value = serde_json::from_slice(&output).expect("comparison report");
    let vault = Vault::open(&directory.0.join("selected")).unwrap();
    let reader = vault.session("support-reader", Mode::Read);
    // The envelope identity must locate deliveries in the production vault.
    // Both programs perform one host read for each visited record.
    for (path, operation) in [("structured", "read_item"), ("markdown", "read_text")] {
        let run = &comparison[path];
        let id = run["invocation_id"].as_str().unwrap();
        let deliveries = reader.materializations(id).unwrap();
        assert_eq!(
            deliveries.events.len() as u64,
            run["host_calls"].as_u64().unwrap()
        );
        assert_eq!(
            deliveries
                .events
                .iter()
                .map(|event| event.content.bytes)
                .sum::<usize>() as u64,
            run["returned_bytes"].as_u64().unwrap(),
        );
        for event in &deliveries.events {
            assert_eq!(event.content.operation, operation);
            if path == "markdown" {
                let range = event.content.line_range.expect("bounded Markdown");
                assert_eq!(range.start_line, 1);
                assert!(range.end_line <= 40);
            }
        }
        for evidence in run["evidence"].as_array().unwrap() {
            assert!(
                deliveries.events.iter().any(|event| {
                    evidence["item_id"] == event.content.item_id
                        && evidence["revision"] == event.content.revision
                }),
                "missing delivered evidence {evidence} for {path}",
            );
        }
    }
    print!("{}", String::from_utf8_lossy(&output));
}

#[test]
fn test_app_008_recovers_a_claim_after_a_post_claim_brief_failure() {
    scenario("recover", None);
}

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        for number in 0.. {
            let path =
                std::env::temp_dir().join(format!("app-retrieval-{}-{number}", process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create retrieval eval directory {path:?}: {error}"),
            }
        }
        unreachable!("temporary directory counter exhausted")
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
