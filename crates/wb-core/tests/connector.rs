//! The name of a display's socket (#40).
use wb_core::connector::{Connector, ConnectorKind, TargetName};

const HDMI: i32 = 4;
const DISPLAY_PORT: i32 = 7;

fn label(physical: i32, name: Option<(i32, u32)>) -> Option<String> {
    let name = name.map(|(technology, instance)| TargetName {
        technology,
        instance,
    });
    Connector::from_windows(physical, name).map(|c| c.label())
}

#[test]
fn a_socket_has_the_drivers_number_within_its_kind() {
    assert_eq!(label(HDMI, Some((5, 1))).as_deref(), Some("HDMI 1"));
    assert_eq!(
        label(DISPLAY_PORT, Some((10, 3))).as_deref(),
        Some("DisplayPort 3")
    );
}

#[test]
fn a_number_is_never_made_up() {
    // The only socket of its kind, nothing read, the number of another kind.
    assert_eq!(label(HDMI, Some((5, 0))).as_deref(), Some("HDMI"));
    assert_eq!(label(DISPLAY_PORT, None).as_deref(), Some("DisplayPort"));
    assert_eq!(label(HDMI, Some((10, 2))).as_deref(), Some("HDMI"));
    // Unknown, DVI and embedded panels have no name.
    for other in [0, 1, 3, 5] {
        assert_eq!(label(other, Some((5, 1))), None);
    }
}

#[test]
fn the_page_gets_kind_and_number() {
    let c = Connector {
        kind: ConnectorKind::DisplayPort,
        number: Some(2),
    };
    let json = serde_json::to_value(c).unwrap();
    assert_eq!(
        json,
        serde_json::json!({ "kind": "display_port", "number": 2 })
    );
}
