use std::process::Command;

fn scenario(name: &str) {
    let result = Command::new("python3")
        .args([
            "-IB",
            "tests/support/continuation.py",
            env!("CARGO_BIN_EXE_context-vault"),
            name,
        ])
        .output()
        .expect("run the CLI continuation scenario");
    assert!(
        result.status.success(),
        "{name}\n{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn test_app_005_failed_programs_preserve_prior_commits() {
    scenario("partial");
}

#[test]
fn test_app_006_lost_completion_and_atomic_evidence_batch() {
    scenario("worker");
}

#[test]
fn test_app_006_planner_resumes_a_filtered_window_from_its_acknowledged_cursor() {
    scenario("planner");
}
