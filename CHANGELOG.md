# Changelog

## [1.1.0] - 2026-08-13

### Changed
- Upgraded to rmcp 3.1.2 and raised the minimum supported Rust version to 1.94.1.
- Added MCP 2026-07-28 stateless request handling while retaining MCP 2025-11-25 initialization compatibility.

### Added
- Per-request identity and protocol metadata, on-demand discovery/cache hints, and the configured Tasks and sealed MRTR approval policies.

## [1.0.0] - 2026-06-09

### Added
- 24 MCP tools across the MES: 4 work centers + 10 work orders/routing + 5 runs/OEE + 2 test yield + 3 traceability
- Work order lifecycle (draft → scheduled → released → in_progress → completed → closed) with:
  - Gated release (requires schedule, routing, and a work center on every operation; assigns output lot)
  - Routing operations carrying digital work instructions
  - Gated close (completed + good output required)
- Production runs with downtime logging and **OEE** = Availability × Performance × Quality
- Factory test yield: first-pass yield and defect-code Pareto
- Material genealogy and recall traceability: forward (where-used) and backward (component) traces
- Work-order audit trail; work-center status reflects active runs
- Serves electronics (test yield), food & beverage (batch release), and manufacturing
  (work instructions, OEE, line monitor, schedule optimizer, recall traceability, work order planner) agents
- Gated floor-control writes (release/close/cancel work order, work center status)
- `adk-mcp-sdk` HealthCheck + validated `mcp-server.toml` manifest
- 11 tests (8 store + 3 manifest); verified end-to-end over MCP stdio
