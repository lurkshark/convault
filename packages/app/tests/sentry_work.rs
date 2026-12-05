use std::path::Path;
use std::process::Command;

fn run_scenario(scenario: &str) {
    let package = Path::new(env!("CARGO_MANIFEST_DIR"));
    let output = Command::new("python3")
        .arg("-I")
        .arg(package.join("tests/support/sentry.py"))
        .arg(env!("CARGO_BIN_EXE_context-vault"))
        .arg(package.join("../../handoff/examples/sentry_planner.py"))
        .arg(scenario)
        .output()
        .expect("start the standard-library CLI test driver");
    assert!(
        output.status.success(),
        "{scenario} process scenario failed\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn test_app_002_replays_and_races_planners_across_cli_processes() {
    run_scenario("planners");
}

#[test]
fn test_app_003_races_workers_and_evaluates_the_remaining_goal() {
    run_scenario("workers");
}

#[test]
fn test_app_004_reconstructs_pinned_assessments_across_vault_sessions() {
    run_scenario("assessments");
}
