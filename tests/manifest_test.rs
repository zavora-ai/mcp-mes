//! Validate mcp-server.toml parses, passes SDK validation, has the right tool
//! count, and gates the floor-control writes.

use adk_mcp_sdk::manifest::ServerManifest;
use std::path::Path;

fn manifest() -> ServerManifest {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("mcp-server.toml");
    ServerManifest::from_file(&path).expect("manifest should parse")
}

#[test]
fn manifest_parses_and_validates() {
    let m = manifest();
    assert!(m.validate().is_empty(), "validation errors: {:?}", m.validate());
    assert_eq!(m.server_id, "mcp_mes");
    assert_eq!(m.tools.len(), 24, "expected 24 declared tools");
}

#[test]
fn floor_control_writes_are_gated() {
    let m = manifest();
    for name in ["release_work_order", "close_work_order", "cancel_work_order", "set_work_center_status"] {
        let t = m.tools.iter().find(|t| t.name == name).unwrap_or_else(|| panic!("{name} present"));
        assert!(t.requires_approval, "{name} must require approval");
    }
}

#[test]
fn reports_are_read_only() {
    use adk_mcp_sdk::risk::RiskClass;
    let m = manifest();
    for name in ["get_oee", "yield_report", "trace_forward", "trace_backward", "search_work_orders", "list_work_centers"] {
        let t = m.tools.iter().find(|t| t.name == name).unwrap();
        assert_eq!(t.risk_class, RiskClass::ReadOnly, "{name} should be read_only");
    }
}
