//! The socket of the card a display hangs on (#40), named by Windows or, on the whole page
//! where the driver answers, by the list of the card's sockets (#47).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectorKind {
    Hdmi,
    DisplayPort,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Connector {
    pub kind: ConnectorKind,
    /// Its number among the sockets of its kind, plugged in or not: from `crate::sockets` always,
    /// from Windows only when there are more. `None` = nobody said. The print on the card may
    /// differ.
    pub number: Option<u32>,
}

/// `DISPLAYCONFIG_TARGET_DEVICE_NAME` of a display's target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetName {
    /// `DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY`.
    pub technology: i32,
    /// One-based within the adapter's targets of this technology; 0 = the only one.
    pub instance: u32,
}

impl ConnectorKind {
    /// `NV_GPU_CONNECTOR_TYPE`, full size and mini.
    pub fn from_nvapi(connector: u32) -> Option<ConnectorKind> {
        match connector {
            0x46 | 0x48 => Some(ConnectorKind::DisplayPort),
            0x61 | 0x63 => Some(ConnectorKind::Hdmi),
            _ => None,
        }
    }
}

impl Connector {
    /// `physical` is WinRT's `DisplayMonitorPhysicalConnectorKind`. A number that belongs to
    /// another kind is not used.
    pub fn from_windows(physical: i32, name: Option<TargetName>) -> Option<Connector> {
        let (kind, technology) = match physical {
            4 => (ConnectorKind::Hdmi, 5),
            7 => (ConnectorKind::DisplayPort, 10),
            _ => return None,
        };
        let number = name
            .filter(|n| n.technology == technology && n.instance > 0)
            .map(|n| n.instance);
        Some(Connector { kind, number })
    }

    /// "HDMI 1", or "HDMI" without a number.
    pub fn label(&self) -> String {
        let kind = match self.kind {
            ConnectorKind::Hdmi => "HDMI",
            ConnectorKind::DisplayPort => "DisplayPort",
        };
        match self.number {
            Some(n) => format!("{kind} {n}"),
            None => kind.to_string(),
        }
    }
}
