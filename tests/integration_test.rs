//! Integration tests for the MES store.

use chrono::Utc;
use mcp_mes::store::MesStore;
use mcp_mes::types::*;

fn store() -> MesStore {
    MesStore::new()
}

fn routing(wc: &str) -> Vec<OperationDef> {
    vec![
        OperationDef { name: "Op1".into(), work_center_id: Some(wc.into()), instructions: "do".into(), std_time_secs: 2.0 },
        OperationDef { name: "Op2".into(), work_center_id: Some(wc.into()), instructions: "do".into(), std_time_secs: 3.0 },
    ]
}

#[test]
fn seeded_data_present() {
    let s = store();
    assert!(!s.list_work_centers(None).is_empty());
    assert!(!s.search_work_orders(None, None, None).is_empty());
}

#[test]
fn release_gated_on_schedule_and_work_centers() {
    let s = store();
    let wc = s.create_work_center("WC", "L", 2.0);
    // Routing with a missing work center on one op.
    let bad_routing = vec![OperationDef { name: "Op1".into(), work_center_id: None, instructions: "".into(), std_time_secs: 1.0 }];
    let wo = s.create_work_order(Domain::Manufacturing, "Widget", "W1", 100, 5, bad_routing, "planner");
    // Can't release a draft (not scheduled).
    assert!(s.release_work_order(&wo.id, "p").is_err());
    let now = Utc::now();
    s.schedule_work_order(&wo.id, "L", now, now + chrono::Duration::hours(8), "p").unwrap();
    // Scheduled, but an op lacks a work center.
    assert!(s.release_work_order(&wo.id, "p").is_err());
    // A proper WO releases and gets a lot code.
    let wo2 = s.create_work_order(Domain::Manufacturing, "Widget", "W1", 100, 5, routing(&wc.id), "planner");
    s.schedule_work_order(&wo2.id, "L", now, now + chrono::Duration::hours(8), "p").unwrap();
    let rel = s.release_work_order(&wo2.id, "p").unwrap();
    assert_eq!(rel.status, WorkOrderStatus::Released);
    assert!(rel.lot_code.is_some());
}

#[test]
fn operations_progress_to_completed() {
    let s = store();
    let wc = s.create_work_center("WC", "L", 2.0);
    let wo = s.create_work_order(Domain::Manufacturing, "Widget", "W1", 10, 5, routing(&wc.id), "p");
    let now = Utc::now();
    s.schedule_work_order(&wo.id, "L", now, now + chrono::Duration::hours(2), "p").unwrap();
    s.release_work_order(&wo.id, "p").unwrap();
    s.start_operation(&wo.id, 1, "op").unwrap();
    let after1 = s.complete_operation(&wo.id, 1, "op").unwrap();
    assert_eq!(after1.status, WorkOrderStatus::InProgress);
    s.start_operation(&wo.id, 2, "op").unwrap();
    let after2 = s.complete_operation(&wo.id, 2, "op").unwrap();
    assert_eq!(after2.status, WorkOrderStatus::Completed, "all ops done -> Completed");
}

#[test]
fn close_requires_completed_and_good_output() {
    let s = store();
    let wc = s.create_work_center("WC", "L", 2.0);
    let wo = s.create_work_order(Domain::Manufacturing, "Widget", "W1", 10, 5, routing(&wc.id), "p");
    let now = Utc::now();
    s.schedule_work_order(&wo.id, "L", now, now + chrono::Duration::hours(2), "p").unwrap();
    s.release_work_order(&wo.id, "p").unwrap();
    // Not completed yet.
    assert!(s.close_work_order(&wo.id, "x", "p").is_err());
    for seq in [1, 2] { s.start_operation(&wo.id, seq, "op").unwrap(); s.complete_operation(&wo.id, seq, "op").unwrap(); }
    // Completed but no good output.
    assert!(s.close_work_order(&wo.id, "x", "p").is_err());
    s.record_output(&wo.id, 9, 1, "op").unwrap();
    let closed = s.close_work_order(&wo.id, "ok", "p").unwrap();
    assert_eq!(closed.status, WorkOrderStatus::Closed);
}

#[test]
fn oee_computation() {
    let s = store();
    // ideal cycle 60s = 1 min/unit.
    let wc = s.create_work_center("WC", "L", 60.0);
    let wo = s.create_work_order(Domain::Manufacturing, "Widget", "W1", 100, 5, routing(&wc.id), "p");
    let run = s.start_run(&wo.id, &wc.id, 100.0).unwrap(); // 100 planned minutes
    s.log_downtime(&run.id, "breakdown", 10.0, false).unwrap(); // 10 unplanned
    s.log_run_output(&run.id, 80, 5).unwrap(); // 85 total, 80 good
    let oee = s.oee(&run.id).unwrap();
    // Availability = (100-0-10)/(100-0) = 0.9
    assert!((oee["availability"].as_f64().unwrap() - 0.9).abs() < 0.01);
    // Performance = ideal_minutes(85*1=85)/run_time(90) = 0.944
    assert!((oee["performance"].as_f64().unwrap() - 0.944).abs() < 0.01);
    // Quality = 80/85 = 0.941
    assert!((oee["quality"].as_f64().unwrap() - 0.941).abs() < 0.01);
}

#[test]
fn yield_and_pareto() {
    let s = store();
    let wc = s.create_work_center("WC", "L", 2.0);
    let wo = s.create_work_order(Domain::Electronics, "Board", "B1", 10, 5, routing(&wc.id), "p");
    s.record_test(&wo.id, "u1", "ICT", TestResult::Pass, None).unwrap();
    s.record_test(&wo.id, "u2", "ICT", TestResult::Fail, Some("solder_bridge".into())).unwrap();
    s.record_test(&wo.id, "u3", "ICT", TestResult::Fail, Some("solder_bridge".into())).unwrap();
    s.record_test(&wo.id, "u4", "ICT", TestResult::Fail, Some("cold_joint".into())).unwrap();
    let y = s.yield_report(Some(&wo.id));
    assert_eq!(y["tested"], 4);
    assert_eq!(y["passed"], 1);
    assert!((y["first_pass_yield"].as_f64().unwrap() - 0.25).abs() < 0.001);
    // Pareto top defect is solder_bridge (2).
    assert_eq!(y["defect_pareto"][0]["defect_code"], "solder_bridge");
    assert_eq!(y["defect_pareto"][0]["count"], 2);
}

#[test]
fn traceability_forward_and_backward() {
    let s = store();
    let wc = s.create_work_center("WC", "L", 2.0);
    let wo = s.create_work_order(Domain::FoodBeverage, "Sauce", "S1", 500, 5, routing(&wc.id), "p");
    let now = Utc::now();
    s.schedule_work_order(&wo.id, "L", now, now + chrono::Duration::hours(8), "p").unwrap();
    s.release_work_order(&wo.id, "p").unwrap();
    s.consume_material(&wo.id, "TOMATO-LOT-9", "Tomato paste", "200kg", Some("sup:Farm".into())).unwrap();
    s.consume_material(&wo.id, "SALT-LOT-3", "Salt", "10kg", None).unwrap();
    // Forward: who used TOMATO-LOT-9?
    let fwd = s.trace_forward("TOMATO-LOT-9");
    assert_eq!(fwd["affected_work_orders"], 1);
    assert_eq!(fwd["where_used"][0]["work_order_id"], wo.id);
    // Backward: what went into the WO?
    let bwd = s.trace_backward(&wo.id);
    assert_eq!(bwd["components"].as_array().unwrap().len(), 2);
}

#[test]
fn run_sets_and_clears_work_center_status() {
    let s = store();
    let wc = s.create_work_center("WC", "L", 2.0);
    let wo = s.create_work_order(Domain::Manufacturing, "W", "W1", 10, 5, routing(&wc.id), "p");
    let run = s.start_run(&wo.id, &wc.id, 60.0).unwrap();
    assert_eq!(s.get_work_center(&wc.id).unwrap().status, WorkCenterStatus::Running);
    s.end_run(&run.id).unwrap();
    assert_eq!(s.get_work_center(&wc.id).unwrap().status, WorkCenterStatus::Idle);
}
