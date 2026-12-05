use std::process::Command;

fn scenario(name: &str) {
    let output = Command::new("python3")
        .args([
            "-IB",
            "tests/support/portability.py",
            env!("CARGO_BIN_EXE_context-vault"),
            name,
        ])
        .output()
        .expect("start the portability scenario");
    assert!(
        output.status.success(),
        "{name}\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    print!("{}", String::from_utf8_lossy(&output.stdout));
}

#[test]
fn test_app_009_rejects_input_and_revision_changes_and_preserves_live_ownership() {
    scenario("review");
}

#[test]
fn test_app_009_moves_historical_work_and_requires_explicit_policy_adoption() {
    scenario("move");
}

#[test]
fn test_app_009_restores_history_with_a_new_epoch_and_revoked_ownership() {
    scenario("restore");
}

#[test]
fn test_app_009_reopens_migrated_work_in_fresh_cli_processes() {
    scenario("migrate");
}

#[test]
fn test_app_010_runs_the_original_sentry_suite_from_a_clean_install() {
    scenario("install");
}
