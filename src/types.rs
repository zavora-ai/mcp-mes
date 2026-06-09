use chrono::{DateTime, NaiveDate, Utc};
use rmcp::schemars;
use serde::{Deserialize, Serialize};

/// Industry domain a MES record serves.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, schemars::JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Domain {
    Electronics,
    FoodBeverage,
    Manufacturing,
    General,
}

// ── work centers / lines ───────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, Serialize, Deserialize, schemars::JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WorkCenterStatus {
    /// Running production.
    Running,
    /// Idle / available.
    Idle,
    /// Stopped for changeover/setup.
    Setup,
    /// Down (breakdown / unplanned).
    Down,
    /// Planned maintenance.
    Maintenance,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct WorkCenter {
    pub id: String,
    pub name: String,
    pub line: String,
    pub status: WorkCenterStatus,
    /// Ideal cycle time in seconds per unit (for OEE performance).
    pub ideal_cycle_secs: f64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

// ── work orders + routing ───────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, Serialize, Deserialize, schemars::JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WorkOrderStatus {
    /// Created, not yet scheduled.
    Draft,
    /// Scheduled to a line/time.
    Scheduled,
    /// Released to the floor (ready to run).
    Released,
    /// In production.
    InProgress,
    /// All operations complete; awaiting disposition.
    Completed,
    /// Quality-released / closed.
    Closed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, schemars::JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OperationStatus {
    Pending,
    InProgress,
    Done,
    Skipped,
}

/// A routing operation (step) within a work order, with work instructions.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Operation {
    pub seq: u32,
    pub name: String,
    pub work_center_id: Option<String>,
    pub status: OperationStatus,
    /// Digital work instructions for the operator.
    pub instructions: String,
    pub std_time_secs: f64,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct WorkOrder {
    pub id: String,
    pub domain: Domain,
    pub product: String,
    pub product_sku: String,
    pub quantity: u32,
    pub status: WorkOrderStatus,
    pub priority: u32,
    pub line: Option<String>,
    pub routing: Vec<Operation>,
    pub scheduled_start: Option<DateTime<Utc>>,
    pub scheduled_end: Option<DateTime<Utc>>,
    /// Output lot/batch code once production starts.
    pub lot_code: Option<String>,
    pub qty_good: u32,
    pub qty_scrap: u32,
    pub disposition_note: Option<String>,
    pub audit_trail: Vec<AuditEntry>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

// ── production runs / OEE ───────────────────────────────────────────────────

/// A downtime event during a run (for OEE availability).
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct DowntimeEvent {
    pub id: String,
    pub reason: String,
    pub minutes: f64,
    /// Whether this was planned (excluded from availability loss).
    pub planned: bool,
    pub at: DateTime<Utc>,
}

/// A production run on a work center for a work order.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ProductionRun {
    pub id: String,
    pub work_order_id: String,
    pub work_center_id: String,
    /// Planned available time for the run, minutes.
    pub planned_minutes: f64,
    pub qty_good: u32,
    pub qty_scrap: u32,
    pub downtime: Vec<DowntimeEvent>,
    pub ended: bool,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
}

// ── test results / yield (electronics) ──────────────────────────────────────

#[derive(Debug, Clone, Copy, Serialize, Deserialize, schemars::JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TestResult {
    Pass,
    Fail,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct TestRecord {
    pub id: String,
    pub work_order_id: String,
    /// Unit serial or sample id.
    pub unit_ref: String,
    pub test_station: String,
    pub result: TestResult,
    /// Failure reason / defect code when failed.
    pub defect_code: Option<String>,
    pub recorded_at: DateTime<Utc>,
}

// ── material genealogy / traceability ───────────────────────────────────────

/// A consumed material lot linked to a work order's output (where-used graph).
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct MaterialConsumption {
    pub id: String,
    pub work_order_id: String,
    /// The component lot/serial consumed.
    pub component_lot: String,
    pub component_name: String,
    pub quantity: String,
    pub supplier_ref: Option<String>,
    pub consumed_at: DateTime<Utc>,
}

// ── shared ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct AuditEntry {
    pub at: DateTime<Utc>,
    pub actor: String,
    pub action: String,
    pub detail: String,
}

/// Input for one routing operation when creating a work order.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct OperationDef {
    pub name: String,
    pub work_center_id: Option<String>,
    #[serde(default)]
    pub instructions: String,
    #[serde(default)]
    pub std_time_secs: f64,
}

/// A date hint (kept for schema friendliness; unused server-side directly).
pub type DateHint = Option<NaiveDate>;
