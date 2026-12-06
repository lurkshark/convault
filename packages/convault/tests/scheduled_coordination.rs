use std::{path::Path, process::Command};

use serde_json::{Value, json};

#[test]
fn test_cv_047_cv_049_cv_050_bounded_coordination_and_restart() {
    let recipe = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/internal/scheduled_coordination");
    let run = Command::new("python3")
        .arg("-IB")
        .arg(recipe.join("demo.py"))
        .arg(env!("CARGO_BIN_EXE_cv"))
        .arg(recipe.join("fixture.json"))
        .output()
        .expect("run the external M6 fixture");
    assert!(
        run.status.success(),
        "fixture failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    let report: Value = serde_json::from_slice(&run.stdout).expect("JSON run report");
    let first = &report["cycles"][0];
    assert_eq!(first["goals"]["completed"], json!(["incident"]));
    assert_eq!(first["tasks"]["completed"], json!(["verify"]));
    assert_eq!(first["tasks"]["unallocated_task_state"], "ready");
    assert_eq!(first["sources"]["latest"], "partial");
    assert_eq!(first["sources"]["last_complete"], "baseline");
    assert_eq!(first["feed"]["checkpoint_version"], 0);
    assert_eq!(first["continuations"]["feed"], true);
    assert_eq!(first["recovery"]["pending_claim"], "external-poll");
    assert_eq!(first["tasks"]["started"], 2);
    assert_eq!(first["tasks"]["stop"], "deadline");

    let overlap = &report["overlap"];
    assert_eq!(overlap["status"], "coalesced");
    assert_eq!(overlap["new_claims"], 0);

    let resumed = &report["cycles"][1];
    assert_eq!(resumed["tasks"]["occupied_at_start"], 1);
    assert_eq!(
        resumed["recovery"]["replayed_current_claim"],
        "external-poll"
    );
    assert_eq!(resumed["recovery"]["provider_writes"], 1);
    assert_eq!(resumed["feed"]["replayed_plan"], true);
    assert_eq!(resumed["feed"]["checkpoint_version"], 1);
    assert_eq!(resumed["continuations"]["feed"], true);
    assert_eq!(resumed["goals"]["completed"], json!(["external"]));
    assert_eq!(overlap["tick_at"], resumed["tick_at"]);
    assert_eq!(report["independent_coordinator_processes"], true);

    let catch_up = &report["cycles"][2];
    assert_eq!(catch_up["feed"]["events"], 1);
    assert_eq!(catch_up["feed"]["checkpoint_version"], 2);
    assert_eq!(catch_up["continuations"]["feed"], false);
    assert_eq!(catch_up["concerns"]["due"], json!([]));

    let idle = &report["cycles"][3];
    assert_eq!(idle["feed"]["events"], 0);
    assert_eq!(idle["feed"]["checkpoint_version"], 3);
    assert_eq!(idle["continuations"]["feed"], false);
    assert!(
        idle["feed"]["semantic_high_water"].as_i64().unwrap()
            > catch_up["feed"]["semantic_high_water"].as_i64().unwrap()
    );
    assert_eq!(idle["caught_up_feed"]["events"], 0);
    assert_eq!(idle["caught_up_feed"]["checkpoint_version"], 3);
    assert_eq!(
        idle["caught_up_feed"]["semantic_high_water"],
        idle["feed"]["semantic_high_water"]
    );
    assert_eq!(
        catch_up["feed"]["semantic_high_water_at_end"],
        idle["feed"]["semantic_high_water"]
    );
    assert_eq!(idle["tasks"]["newly_eligible"], "timed");
    assert_eq!(idle["concerns"]["due"], json!(["time-review"]));
    assert_eq!(report["sweep"]["remaining_stable_goals"], json!([]));
    assert_eq!(report["sweep"]["remaining_stable_concerns"], json!([]));
    assert!(!String::from_utf8_lossy(&run.stdout).contains("\"token\""));
}
