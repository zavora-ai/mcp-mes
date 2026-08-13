use crate::store::MesStore;
use crate::types::*;
use adk_mcp_sdk::{HealthCheck, HealthStatus};
use chrono::{DateTime, Duration, Utc};
use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::Deserialize;
use std::sync::Arc;

fn dactor() -> String { "agent".into() }

// ── inputs ────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CreateWcInput { pub name: String, pub line: String, #[serde(default = "dcycle")] pub ideal_cycle_secs: f64 }
fn dcycle() -> f64 { 1.0 }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct IdInput { pub id: String }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ListWcInput { pub line: Option<String> }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SetWcStatusInput { pub id: String, pub status: WorkCenterStatus }

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CreateWoInput {
    #[serde(default = "ddomain")] pub domain: Domain,
    pub product: String, pub product_sku: String, pub quantity: u32,
    #[serde(default = "dprio")] pub priority: u32,
    #[serde(default)] pub routing: Vec<OperationDef>,
    #[serde(default = "dactor")] pub created_by: String,
}
fn ddomain() -> Domain { Domain::Manufacturing }
fn dprio() -> u32 { 5 }

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SearchWoInput { pub domain: Option<Domain>, pub status: Option<WorkOrderStatus>, pub line: Option<String> }

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ScheduleInput { pub id: String, pub line: String, /// Start (RFC3339); defaults to now.
    pub start: Option<String>, /// Duration in hours from start (default 8).
    pub hours: Option<f64>, #[serde(default = "dactor")] pub actor: String }

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct WoActorInput { pub id: String, #[serde(default = "dactor")] pub actor: String }

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct OpInput { pub work_order_id: String, pub seq: u32, #[serde(default = "dactor")] pub actor: String }

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct OutputInput { pub work_order_id: String, pub good: u32, #[serde(default)] pub scrap: u32, #[serde(default = "dactor")] pub actor: String }

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CloseWoInput { pub id: String, #[serde(default)] pub note: String, #[serde(default = "dactor")] pub actor: String }

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CancelWoInput { pub id: String, pub reason: String, #[serde(default = "dactor")] pub actor: String }

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct StartRunInput { pub work_order_id: String, pub work_center_id: String, pub planned_minutes: f64 }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RunOutputInput { pub run_id: String, pub good: u32, #[serde(default)] pub scrap: u32 }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct DowntimeInput { pub run_id: String, pub reason: String, pub minutes: f64, #[serde(default)] pub planned: bool }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RunIdInput { pub run_id: String }

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RecordTestInput { pub work_order_id: String, pub unit_ref: String, #[serde(default = "dstation")] pub test_station: String, pub result: TestResult, pub defect_code: Option<String> }
fn dstation() -> String { "default".into() }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct YieldInput { pub work_order_id: Option<String> }

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ConsumeInput { pub work_order_id: String, pub component_lot: String, pub component_name: String, #[serde(default = "dqty")] pub quantity: String, pub supplier_ref: Option<String> }
fn dqty() -> String { "n/a".into() }
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ComponentLotInput { pub component_lot: String }

// ── server ──────────────────────────────────────────────────────────────

#[derive(Clone)]
pub struct MesServer { pub store: Arc<MesStore> }

#[tool_router]
impl MesServer {
    // ── work centers ─────────────────────────────────────────────────────

    #[tool(description = "Register a work center / line station with an ideal cycle time (secs/unit) used for OEE.")]
    fn create_work_center(&self, Parameters(i): Parameters<CreateWcInput>) -> String {
        let w = self.store.create_work_center(&i.name, &i.line, i.ideal_cycle_secs);
        serde_json::to_string_pretty(&serde_json::json!({"work_center_id": w.id, "status": w.status})).unwrap()
    }

    #[tool(description = "Get a work center.")]
    fn get_work_center(&self, Parameters(i): Parameters<IdInput>) -> String {
        match self.store.get_work_center(&i.id) { Some(w) => serde_json::to_string_pretty(&w).unwrap(), None => format!("Work center not found: {}", i.id) }
    }

    #[tool(description = "List work centers, optionally by line. Use for production-line monitoring.")]
    fn list_work_centers(&self, Parameters(i): Parameters<ListWcInput>) -> String {
        let w = self.store.list_work_centers(i.line.as_deref());
        serde_json::to_string_pretty(&serde_json::json!({"count": w.len(), "work_centers": w})).unwrap()
    }

    #[tool(description = "Set a work center status (running/idle/setup/down/maintenance). Gated.")]
    fn set_work_center_status(&self, Parameters(i): Parameters<SetWcStatusInput>) -> String {
        match self.store.set_work_center_status(&i.id, i.status) { Ok(w) => serde_json::to_string_pretty(&serde_json::json!({"id": w.id, "status": w.status})).unwrap(), Err(e) => format!("Error: {e}") }
    }

    // ── work orders ───────────────────────────────────────────────────────

    #[tool(description = "Create a work order with a routing (ordered operations, each with optional work center and digital work instructions).")]
    fn create_work_order(&self, Parameters(i): Parameters<CreateWoInput>) -> String {
        let wo = self.store.create_work_order(i.domain, &i.product, &i.product_sku, i.quantity, i.priority, i.routing, &i.created_by);
        serde_json::to_string_pretty(&serde_json::json!({"work_order_id": wo.id, "status": wo.status, "operations": wo.routing.len()})).unwrap()
    }

    #[tool(description = "Get a work order with its routing, output counts, and audit trail.")]
    fn get_work_order(&self, Parameters(i): Parameters<IdInput>) -> String {
        match self.store.get_work_order(&i.id) { Some(w) => serde_json::to_string_pretty(&w).unwrap(), None => format!("Work order not found: {}", i.id) }
    }

    #[tool(description = "Search work orders by domain/status/line (priority then schedule order).")]
    fn search_work_orders(&self, Parameters(i): Parameters<SearchWoInput>) -> String {
        let ws = self.store.search_work_orders(i.domain, i.status, i.line.as_deref());
        let out: Vec<serde_json::Value> = ws.iter().map(|w| serde_json::json!({"id": w.id, "product": w.product, "qty": w.quantity, "status": w.status, "priority": w.priority, "line": w.line})).collect();
        serde_json::to_string_pretty(&serde_json::json!({"count": out.len(), "work_orders": out})).unwrap()
    }

    #[tool(description = "Schedule a work order to a line and time window. start is RFC3339 (defaults now); hours sets the window (default 8).")]
    fn schedule_work_order(&self, Parameters(i): Parameters<ScheduleInput>) -> String {
        let start: DateTime<Utc> = i.start.as_deref().and_then(|s| DateTime::parse_from_rfc3339(s).ok().map(|d| d.with_timezone(&Utc))).unwrap_or_else(Utc::now);
        let end = start + Duration::minutes((i.hours.unwrap_or(8.0) * 60.0) as i64);
        match self.store.schedule_work_order(&i.id, &i.line, start, end, &i.actor) {
            Ok(w) => serde_json::to_string_pretty(&serde_json::json!({"id": w.id, "status": w.status, "line": w.line, "scheduled_start": w.scheduled_start, "scheduled_end": w.scheduled_end})).unwrap(),
            Err(e) => format!("Error: {e}"),
        }
    }

    #[tool(description = "Release a scheduled work order to the floor. Gated: requires a line, a routing, and a work center on every operation; assigns an output lot code.")]
    fn release_work_order(&self, Parameters(i): Parameters<WoActorInput>) -> String {
        match self.store.release_work_order(&i.id, &i.actor) {
            Ok(w) => serde_json::to_string_pretty(&serde_json::json!({"id": w.id, "status": w.status, "lot_code": w.lot_code})).unwrap(), Err(e) => format!("Error: {e}") }
    }

    #[tool(description = "Start a routing operation by sequence number (moves the work order to InProgress).")]
    fn start_operation(&self, Parameters(i): Parameters<OpInput>) -> String {
        match self.store.start_operation(&i.work_order_id, i.seq, &i.actor) {
            Ok(op) => serde_json::to_string_pretty(&serde_json::json!({"seq": op.seq, "name": op.name, "status": op.status})).unwrap(), Err(e) => format!("Error: {e}") }
    }

    #[tool(description = "Complete a routing operation; when all are done the work order becomes Completed.")]
    fn complete_operation(&self, Parameters(i): Parameters<OpInput>) -> String {
        match self.store.complete_operation(&i.work_order_id, i.seq, &i.actor) {
            Ok(w) => serde_json::to_string_pretty(&serde_json::json!({"id": w.id, "status": w.status})).unwrap(), Err(e) => format!("Error: {e}") }
    }

    #[tool(description = "Record produced output (good/scrap) against a work order.")]
    fn record_output(&self, Parameters(i): Parameters<OutputInput>) -> String {
        match self.store.record_output(&i.work_order_id, i.good, i.scrap, &i.actor) {
            Ok(w) => serde_json::to_string_pretty(&serde_json::json!({"id": w.id, "qty_good": w.qty_good, "qty_scrap": w.qty_scrap})).unwrap(), Err(e) => format!("Error: {e}") }
    }

    #[tool(description = "Close/disposition a Completed work order (requires good output). Gated.")]
    fn close_work_order(&self, Parameters(i): Parameters<CloseWoInput>) -> String {
        match self.store.close_work_order(&i.id, &i.note, &i.actor) {
            Ok(w) => serde_json::to_string_pretty(&serde_json::json!({"id": w.id, "status": w.status})).unwrap(), Err(e) => format!("Error: {e}") }
    }

    #[tool(description = "Cancel a work order with a reason. Gated.")]
    fn cancel_work_order(&self, Parameters(i): Parameters<CancelWoInput>) -> String {
        match self.store.cancel_work_order(&i.id, &i.reason, &i.actor) {
            Ok(w) => serde_json::to_string_pretty(&serde_json::json!({"id": w.id, "status": w.status})).unwrap(), Err(e) => format!("Error: {e}") }
    }

    // ── runs / OEE ─────────────────────────────────────────────────────────

    #[tool(description = "Start a production run for a work order on a work center, with planned available minutes. Sets the work center Running.")]
    fn start_run(&self, Parameters(i): Parameters<StartRunInput>) -> String {
        match self.store.start_run(&i.work_order_id, &i.work_center_id, i.planned_minutes) {
            Ok(r) => serde_json::to_string_pretty(&serde_json::json!({"run_id": r.id, "started_at": r.started_at})).unwrap(), Err(e) => format!("Error: {e}") }
    }

    #[tool(description = "Log good/scrap counts against a run.")]
    fn log_run_output(&self, Parameters(i): Parameters<RunOutputInput>) -> String {
        match self.store.log_run_output(&i.run_id, i.good, i.scrap) {
            Ok(r) => serde_json::to_string_pretty(&serde_json::json!({"run_id": r.id, "good": r.qty_good, "scrap": r.qty_scrap})).unwrap(), Err(e) => format!("Error: {e}") }
    }

    #[tool(description = "Log a downtime event on a run (planned or unplanned) for OEE availability.")]
    fn log_downtime(&self, Parameters(i): Parameters<DowntimeInput>) -> String {
        match self.store.log_downtime(&i.run_id, &i.reason, i.minutes, i.planned) {
            Ok(r) => serde_json::to_string_pretty(&serde_json::json!({"run_id": r.id, "downtime_events": r.downtime.len()})).unwrap(), Err(e) => format!("Error: {e}") }
    }

    #[tool(description = "End a production run (sets the work center Idle).")]
    fn end_run(&self, Parameters(i): Parameters<RunIdInput>) -> String {
        match self.store.end_run(&i.run_id) {
            Ok(r) => serde_json::to_string_pretty(&serde_json::json!({"run_id": r.id, "ended_at": r.ended_at})).unwrap(), Err(e) => format!("Error: {e}") }
    }

    #[tool(description = "Compute OEE (Availability × Performance × Quality) for a run, with the component factors and counts.")]
    fn get_oee(&self, Parameters(i): Parameters<RunIdInput>) -> String {
        match self.store.oee(&i.run_id) { Some(v) => serde_json::to_string_pretty(&v).unwrap(), None => format!("Run not found: {}", i.run_id) }
    }

    // ── tests / yield ─────────────────────────────────────────────────────

    #[tool(description = "Record a unit test result (pass/fail with defect code) against a work order. Use for factory test yield.")]
    fn record_test(&self, Parameters(i): Parameters<RecordTestInput>) -> String {
        match self.store.record_test(&i.work_order_id, &i.unit_ref, &i.test_station, i.result, i.defect_code) {
            Ok(t) => serde_json::to_string_pretty(&serde_json::json!({"test_id": t.id, "result": t.result})).unwrap(), Err(e) => format!("Error: {e}") }
    }

    #[tool(description = "First-pass yield and a defect-code Pareto, for one work order or across all.")]
    fn yield_report(&self, Parameters(i): Parameters<YieldInput>) -> String {
        serde_json::to_string_pretty(&self.store.yield_report(i.work_order_id.as_deref())).unwrap()
    }

    // ── traceability ─────────────────────────────────────────────────────

    #[tool(description = "Record consumption of a component lot/serial into a work order (builds the genealogy graph).")]
    fn consume_material(&self, Parameters(i): Parameters<ConsumeInput>) -> String {
        match self.store.consume_material(&i.work_order_id, &i.component_lot, &i.component_name, &i.quantity, i.supplier_ref) {
            Ok(c) => serde_json::to_string_pretty(&serde_json::json!({"consumption_id": c.id, "component_lot": c.component_lot})).unwrap(), Err(e) => format!("Error: {e}") }
    }

    #[tool(description = "Forward trace (recall): given a component lot, list the work orders and output lots that used it.")]
    fn trace_forward(&self, Parameters(i): Parameters<ComponentLotInput>) -> String {
        serde_json::to_string_pretty(&self.store.trace_forward(&i.component_lot)).unwrap()
    }

    #[tool(description = "Backward trace: given a work order, list all component lots consumed into it.")]
    fn trace_backward(&self, Parameters(i): Parameters<IdInput>) -> String {
        serde_json::to_string_pretty(&self.store.trace_backward(&i.id)).unwrap()
    }
}

#[async_trait::async_trait]
impl HealthCheck for MesServer {
    async fn check_health(&self) -> HealthStatus {
        HealthStatus { healthy: true, message: Some("operational".into()), latency_ms: Some(1) }
    }
}

adk_mcp_sdk::mcp_2026_server! {
    server: MesServer,
    task_tools: ["start_run", "log_run_output", "end_run"],
    approval_tools: ["set_work_center_status", "release_work_order", "close_work_order", "cancel_work_order"],
    cache_ttl_ms: 60_000,
}
