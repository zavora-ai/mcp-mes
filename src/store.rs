use crate::types::*;
use chrono::{DateTime, Utc};
use std::collections::HashMap;
use std::sync::Mutex;
use uuid::Uuid;

/// In-memory MES store. Sample data is fictitious.
pub struct MesStore {
    work_centers: Mutex<HashMap<String, WorkCenter>>,
    work_orders: Mutex<HashMap<String, WorkOrder>>,
    runs: Mutex<HashMap<String, ProductionRun>>,
    tests: Mutex<Vec<TestRecord>>,
    consumption: Mutex<Vec<MaterialConsumption>>,
    seq: Mutex<u64>,
}

impl Default for MesStore {
    fn default() -> Self {
        Self::new()
    }
}

impl MesStore {
    pub fn new() -> Self {
        let s = Self {
            work_centers: Mutex::new(HashMap::new()),
            work_orders: Mutex::new(HashMap::new()),
            runs: Mutex::new(HashMap::new()),
            tests: Mutex::new(Vec::new()),
            consumption: Mutex::new(Vec::new()),
            seq: Mutex::new(1000),
        };
        s.seed();
        s
    }

    fn next(&self, prefix: &str) -> String {
        let mut n = self.seq.lock().unwrap();
        *n += 1;
        format!("{prefix}-{}", *n)
    }

    fn audit(wo: &mut WorkOrder, actor: &str, action: &str, detail: impl Into<String>) {
        wo.audit_trail.push(AuditEntry { at: Utc::now(), actor: actor.to_string(), action: action.to_string(), detail: detail.into() });
        wo.updated_at = Utc::now();
    }

    // ── work centers ────────────────────────────────────────────────────────

    pub fn create_work_center(&self, name: &str, line: &str, ideal_cycle_secs: f64) -> WorkCenter {
        let now = Utc::now();
        let wc = WorkCenter { id: self.next("WC"), name: name.to_string(), line: line.to_string(), status: WorkCenterStatus::Idle, ideal_cycle_secs, created_at: now, updated_at: now };
        self.work_centers.lock().unwrap().insert(wc.id.clone(), wc.clone());
        wc
    }

    pub fn get_work_center(&self, id: &str) -> Option<WorkCenter> {
        self.work_centers.lock().unwrap().get(id).cloned()
    }

    pub fn list_work_centers(&self, line: Option<&str>) -> Vec<WorkCenter> {
        let mut v: Vec<WorkCenter> = self.work_centers.lock().unwrap().values().filter(|w| line.is_none_or(|l| w.line == l)).cloned().collect();
        v.sort_by(|a, b| a.id.cmp(&b.id));
        v
    }

    pub fn set_work_center_status(&self, id: &str, status: WorkCenterStatus) -> Result<WorkCenter, String> {
        let mut wcs = self.work_centers.lock().unwrap();
        let w = wcs.get_mut(id).ok_or_else(|| format!("Work center not found: {id}"))?;
        w.status = status;
        w.updated_at = Utc::now();
        Ok(w.clone())
    }

    // ── work orders ─────────────────────────────────────────────────────────

    pub fn create_work_order(&self, domain: Domain, product: &str, sku: &str, quantity: u32, priority: u32, routing: Vec<OperationDef>, created_by: &str) -> WorkOrder {
        let ops: Vec<Operation> = routing.into_iter().enumerate().map(|(i, d)| Operation {
            seq: (i + 1) as u32,
            name: d.name,
            work_center_id: d.work_center_id,
            status: OperationStatus::Pending,
            instructions: d.instructions,
            std_time_secs: d.std_time_secs,
            started_at: None,
            completed_at: None,
        }).collect();
        let id = self.next("WO");
        let now = Utc::now();
        let mut wo = WorkOrder {
            id: id.clone(), domain, product: product.to_string(), product_sku: sku.to_string(), quantity,
            status: WorkOrderStatus::Draft, priority, line: None, routing: ops,
            scheduled_start: None, scheduled_end: None, lot_code: None,
            qty_good: 0, qty_scrap: 0, disposition_note: None, audit_trail: Vec::new(),
            created_at: now, updated_at: now,
        };
        Self::audit(&mut wo, created_by, "created", format!("{quantity}x {product}"));
        self.work_orders.lock().unwrap().insert(id.clone(), wo.clone());
        wo
    }

    pub fn get_work_order(&self, id: &str) -> Option<WorkOrder> {
        self.work_orders.lock().unwrap().get(id).cloned()
    }

    pub fn search_work_orders(&self, domain: Option<Domain>, status: Option<WorkOrderStatus>, line: Option<&str>) -> Vec<WorkOrder> {
        let mut v: Vec<WorkOrder> = self
            .work_orders
            .lock()
            .unwrap()
            .values()
            .filter(|w| domain.is_none_or(|d| w.domain == d) && status.is_none_or(|s| w.status == s) && line.is_none_or(|l| w.line.as_deref() == Some(l)))
            .cloned()
            .collect();
        // Highest priority first, then earliest scheduled.
        v.sort_by(|a, b| b.priority.cmp(&a.priority).then(a.scheduled_start.cmp(&b.scheduled_start)));
        v
    }

    pub fn schedule_work_order(&self, id: &str, line: &str, start: DateTime<Utc>, end: DateTime<Utc>, actor: &str) -> Result<WorkOrder, String> {
        let mut wos = self.work_orders.lock().unwrap();
        let wo = wos.get_mut(id).ok_or_else(|| format!("Work order not found: {id}"))?;
        if matches!(wo.status, WorkOrderStatus::Closed | WorkOrderStatus::Cancelled) {
            return Err(format!("Cannot schedule a {:?} work order", wo.status));
        }
        wo.line = Some(line.to_string());
        wo.scheduled_start = Some(start);
        wo.scheduled_end = Some(end);
        if wo.status == WorkOrderStatus::Draft {
            wo.status = WorkOrderStatus::Scheduled;
        }
        Self::audit(wo, actor, "scheduled", format!("line {line}"));
        Ok(wo.clone())
    }

    /// Release a work order to the floor. Gated: must be scheduled to a line,
    /// have a routing, and every operation must have a work center assigned.
    pub fn release_work_order(&self, id: &str, actor: &str) -> Result<WorkOrder, String> {
        let mut wos = self.work_orders.lock().unwrap();
        let wo = wos.get_mut(id).ok_or_else(|| format!("Work order not found: {id}"))?;
        if wo.status != WorkOrderStatus::Scheduled {
            return Err(format!("Can only release a Scheduled work order (is {:?})", wo.status));
        }
        if wo.routing.is_empty() {
            return Err("Cannot release: no routing operations defined".into());
        }
        if wo.routing.iter().any(|o| o.work_center_id.is_none()) {
            return Err("Cannot release: every operation must have a work center assigned".into());
        }
        wo.status = WorkOrderStatus::Released;
        wo.lot_code = Some(format!("LOT-{}-{}", wo.product_sku, &Uuid::new_v4().simple().to_string()[..6].to_uppercase()));
        Self::audit(wo, actor, "released", format!("lot {}", wo.lot_code.as_deref().unwrap_or("")));
        Ok(wo.clone())
    }

    /// Start the next pending operation (also moves the WO to InProgress).
    pub fn start_operation(&self, wo_id: &str, seq: u32, actor: &str) -> Result<Operation, String> {
        let mut wos = self.work_orders.lock().unwrap();
        let wo = wos.get_mut(wo_id).ok_or_else(|| format!("Work order not found: {wo_id}"))?;
        if !matches!(wo.status, WorkOrderStatus::Released | WorkOrderStatus::InProgress) {
            return Err(format!("Work order must be Released/InProgress to run operations (is {:?})", wo.status));
        }
        let op = wo.routing.iter_mut().find(|o| o.seq == seq).ok_or_else(|| format!("Operation seq {seq} not found"))?;
        if op.status != OperationStatus::Pending {
            return Err(format!("Operation {seq} is {:?}, not Pending", op.status));
        }
        op.status = OperationStatus::InProgress;
        op.started_at = Some(Utc::now());
        let out = op.clone();
        wo.status = WorkOrderStatus::InProgress;
        Self::audit(wo, actor, "op_started", format!("seq {seq}"));
        Ok(out)
    }

    /// Complete an operation; when all are done, the WO becomes Completed.
    pub fn complete_operation(&self, wo_id: &str, seq: u32, actor: &str) -> Result<WorkOrder, String> {
        let mut wos = self.work_orders.lock().unwrap();
        let wo = wos.get_mut(wo_id).ok_or_else(|| format!("Work order not found: {wo_id}"))?;
        {
            let op = wo.routing.iter_mut().find(|o| o.seq == seq).ok_or_else(|| format!("Operation seq {seq} not found"))?;
            if op.status == OperationStatus::Done {
                return Err(format!("Operation {seq} already done"));
            }
            op.status = OperationStatus::Done;
            op.completed_at = Some(Utc::now());
        }
        if wo.routing.iter().all(|o| matches!(o.status, OperationStatus::Done | OperationStatus::Skipped)) {
            wo.status = WorkOrderStatus::Completed;
        }
        Self::audit(wo, actor, "op_completed", format!("seq {seq}"));
        Ok(wo.clone())
    }

    pub fn record_output(&self, wo_id: &str, good: u32, scrap: u32, actor: &str) -> Result<WorkOrder, String> {
        let mut wos = self.work_orders.lock().unwrap();
        let wo = wos.get_mut(wo_id).ok_or_else(|| format!("Work order not found: {wo_id}"))?;
        wo.qty_good += good;
        wo.qty_scrap += scrap;
        Self::audit(wo, actor, "output", format!("+{good} good, +{scrap} scrap"));
        Ok(wo.clone())
    }

    /// Disposition/close a completed work order. Gated: must be Completed and
    /// have produced at least one good unit.
    pub fn close_work_order(&self, wo_id: &str, note: &str, actor: &str) -> Result<WorkOrder, String> {
        let mut wos = self.work_orders.lock().unwrap();
        let wo = wos.get_mut(wo_id).ok_or_else(|| format!("Work order not found: {wo_id}"))?;
        if wo.status != WorkOrderStatus::Completed {
            return Err(format!("Can only close a Completed work order (is {:?})", wo.status));
        }
        if wo.qty_good == 0 {
            return Err("Cannot close: no good output recorded".into());
        }
        wo.status = WorkOrderStatus::Closed;
        wo.disposition_note = Some(note.to_string());
        Self::audit(wo, actor, "closed", note);
        Ok(wo.clone())
    }

    pub fn cancel_work_order(&self, wo_id: &str, reason: &str, actor: &str) -> Result<WorkOrder, String> {
        let mut wos = self.work_orders.lock().unwrap();
        let wo = wos.get_mut(wo_id).ok_or_else(|| format!("Work order not found: {wo_id}"))?;
        if matches!(wo.status, WorkOrderStatus::Closed | WorkOrderStatus::Cancelled) {
            return Err(format!("Cannot cancel a {:?} work order", wo.status));
        }
        wo.status = WorkOrderStatus::Cancelled;
        Self::audit(wo, actor, "cancelled", reason);
        Ok(wo.clone())
    }

    // ── production runs / OEE ───────────────────────────────────────────────

    pub fn start_run(&self, wo_id: &str, wc_id: &str, planned_minutes: f64) -> Result<ProductionRun, String> {
        if self.get_work_order(wo_id).is_none() {
            return Err(format!("Work order not found: {wo_id}"));
        }
        if self.get_work_center(wc_id).is_none() {
            return Err(format!("Work center not found: {wc_id}"));
        }
        let run = ProductionRun {
            id: self.next("RUN"),
            work_order_id: wo_id.to_string(),
            work_center_id: wc_id.to_string(),
            planned_minutes,
            qty_good: 0,
            qty_scrap: 0,
            downtime: Vec::new(),
            ended: false,
            started_at: Utc::now(),
            ended_at: None,
        };
        self.runs.lock().unwrap().insert(run.id.clone(), run.clone());
        let _ = self.set_work_center_status(wc_id, WorkCenterStatus::Running);
        Ok(run)
    }

    pub fn log_run_output(&self, run_id: &str, good: u32, scrap: u32) -> Result<ProductionRun, String> {
        let mut runs = self.runs.lock().unwrap();
        let r = runs.get_mut(run_id).ok_or_else(|| format!("Run not found: {run_id}"))?;
        if r.ended {
            return Err("Run already ended".into());
        }
        r.qty_good += good;
        r.qty_scrap += scrap;
        Ok(r.clone())
    }

    pub fn log_downtime(&self, run_id: &str, reason: &str, minutes: f64, planned: bool) -> Result<ProductionRun, String> {
        let mut runs = self.runs.lock().unwrap();
        let r = runs.get_mut(run_id).ok_or_else(|| format!("Run not found: {run_id}"))?;
        r.downtime.push(DowntimeEvent { id: format!("DT-{}", &Uuid::new_v4().simple().to_string()[..8]), reason: reason.to_string(), minutes, planned, at: Utc::now() });
        Ok(r.clone())
    }

    pub fn end_run(&self, run_id: &str) -> Result<ProductionRun, String> {
        let mut runs = self.runs.lock().unwrap();
        let r = runs.get_mut(run_id).ok_or_else(|| format!("Run not found: {run_id}"))?;
        r.ended = true;
        r.ended_at = Some(Utc::now());
        let wc = r.work_center_id.clone();
        let out = r.clone();
        drop(runs);
        let _ = self.set_work_center_status(&wc, WorkCenterStatus::Idle);
        Ok(out)
    }

    pub fn get_run(&self, id: &str) -> Option<ProductionRun> {
        self.runs.lock().unwrap().get(id).cloned()
    }

    /// Compute OEE = Availability × Performance × Quality for a run.
    pub fn oee(&self, run_id: &str) -> Option<serde_json::Value> {
        let r = self.get_run(run_id)?;
        let wc = self.get_work_center(&r.work_center_id)?;
        let unplanned_dt: f64 = r.downtime.iter().filter(|d| !d.planned).map(|d| d.minutes).sum();
        let planned_dt: f64 = r.downtime.iter().filter(|d| d.planned).map(|d| d.minutes).sum();
        // Availability = run time / planned production time.
        let planned_prod = (r.planned_minutes - planned_dt).max(0.0);
        let run_time = (planned_prod - unplanned_dt).max(0.0);
        let availability = if planned_prod > 0.0 { run_time / planned_prod } else { 0.0 };
        // Performance = (ideal cycle × total count) / run time.
        let total = (r.qty_good + r.qty_scrap) as f64;
        let ideal_minutes = wc.ideal_cycle_secs * total / 60.0;
        let performance = if run_time > 0.0 { (ideal_minutes / run_time).min(1.0) } else { 0.0 };
        // Quality = good / total.
        let quality = if total > 0.0 { r.qty_good as f64 / total } else { 0.0 };
        let oee = availability * performance * quality;
        Some(serde_json::json!({
            "run_id": run_id,
            "availability": round3(availability),
            "performance": round3(performance),
            "quality": round3(quality),
            "oee": round3(oee),
            "good": r.qty_good, "scrap": r.qty_scrap,
            "planned_minutes": r.planned_minutes,
            "unplanned_downtime_min": unplanned_dt,
            "planned_downtime_min": planned_dt,
        }))
    }

    // ── tests / yield ─────────────────────────────────────────────────────

    pub fn record_test(&self, wo_id: &str, unit_ref: &str, station: &str, result: TestResult, defect_code: Option<String>) -> Result<TestRecord, String> {
        if self.get_work_order(wo_id).is_none() {
            return Err(format!("Work order not found: {wo_id}"));
        }
        let t = TestRecord { id: self.next("TST"), work_order_id: wo_id.to_string(), unit_ref: unit_ref.to_string(), test_station: station.to_string(), result, defect_code, recorded_at: Utc::now() };
        self.tests.lock().unwrap().push(t.clone());
        Ok(t)
    }

    /// First-pass yield + Pareto of defect codes for a work order (or all).
    pub fn yield_report(&self, wo_id: Option<&str>) -> serde_json::Value {
        let tests = self.tests.lock().unwrap();
        let scoped: Vec<&TestRecord> = tests.iter().filter(|t| wo_id.is_none_or(|w| t.work_order_id == w)).collect();
        let total = scoped.len();
        let passed = scoped.iter().filter(|t| t.result == TestResult::Pass).count();
        let fpy = if total > 0 { passed as f64 / total as f64 } else { 0.0 };
        let mut pareto: HashMap<String, usize> = HashMap::new();
        for t in scoped.iter().filter(|t| t.result == TestResult::Fail) {
            *pareto.entry(t.defect_code.clone().unwrap_or_else(|| "unspecified".into())).or_insert(0) += 1;
        }
        let mut top: Vec<(String, usize)> = pareto.into_iter().collect();
        top.sort_by(|a, b| b.1.cmp(&a.1));
        serde_json::json!({
            "work_order_id": wo_id,
            "tested": total,
            "passed": passed,
            "failed": total - passed,
            "first_pass_yield": round3(fpy),
            "defect_pareto": top.iter().map(|(c, n)| serde_json::json!({"defect_code": c, "count": n})).collect::<Vec<_>>(),
        })
    }

    // ── material genealogy / traceability ───────────────────────────────────

    pub fn consume_material(&self, wo_id: &str, component_lot: &str, component_name: &str, quantity: &str, supplier_ref: Option<String>) -> Result<MaterialConsumption, String> {
        if self.get_work_order(wo_id).is_none() {
            return Err(format!("Work order not found: {wo_id}"));
        }
        let c = MaterialConsumption { id: self.next("MC"), work_order_id: wo_id.to_string(), component_lot: component_lot.to_string(), component_name: component_name.to_string(), quantity: quantity.to_string(), supplier_ref, consumed_at: Utc::now() };
        self.consumption.lock().unwrap().push(c.clone());
        Ok(c)
    }

    /// Forward trace: given a component lot, which work orders / output lots used it.
    pub fn trace_forward(&self, component_lot: &str) -> serde_json::Value {
        let cons = self.consumption.lock().unwrap();
        let wos = self.work_orders.lock().unwrap();
        let affected: Vec<serde_json::Value> = cons
            .iter()
            .filter(|c| c.component_lot == component_lot)
            .filter_map(|c| wos.get(&c.work_order_id).map(|wo| serde_json::json!({
                "work_order_id": wo.id, "product": wo.product, "output_lot": wo.lot_code, "status": wo.status, "qty_good": wo.qty_good,
            })))
            .collect();
        serde_json::json!({"component_lot": component_lot, "affected_work_orders": affected.len(), "where_used": affected})
    }

    /// Backward trace: given a work order, all component lots that went into it.
    pub fn trace_backward(&self, wo_id: &str) -> serde_json::Value {
        let cons = self.consumption.lock().unwrap();
        let used: Vec<&MaterialConsumption> = cons.iter().filter(|c| c.work_order_id == wo_id).collect();
        let wo = self.get_work_order(wo_id);
        serde_json::json!({
            "work_order_id": wo_id,
            "output_lot": wo.and_then(|w| w.lot_code),
            "components": used.iter().map(|c| serde_json::json!({"component_lot": c.component_lot, "name": c.component_name, "quantity": c.quantity, "supplier_ref": c.supplier_ref})).collect::<Vec<_>>(),
        })
    }

    // ── seed ────────────────────────────────────────────────────────────

    fn seed(&self) {
        let wc1 = self.create_work_center("SMT Line 1", "L1", 2.0);
        let _wc2 = self.create_work_center("Pack Station", "L1", 5.0);

        let wo = self.create_work_order(
            Domain::Electronics, "Sensor Board", "SB-100", 1000, 5,
            vec![
                OperationDef { name: "SMT placement".into(), work_center_id: Some(wc1.id.clone()), instructions: "Load reel A1, run program P-100".into(), std_time_secs: 2.0 },
                OperationDef { name: "Reflow".into(), work_center_id: Some(wc1.id.clone()), instructions: "Profile RF-7".into(), std_time_secs: 3.0 },
                OperationDef { name: "Test".into(), work_center_id: Some(wc1.id.clone()), instructions: "ICT fixture F-22".into(), std_time_secs: 4.0 },
            ],
            "planner",
        );
        let start = Utc::now();
        let _ = self.schedule_work_order(&wo.id, "L1", start, start + chrono::Duration::hours(8), "planner");
        let _ = self.release_work_order(&wo.id, "planner");
        let _ = self.consume_material(&wo.id, "REEL-A1-2026", "MCU IC", "1000 pcs", Some("sup:Acme".into()));
    }
}

fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}
