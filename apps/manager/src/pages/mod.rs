//! The pages of the window. [`PAGES`] is the one place to add a page to.

mod bus;
mod ecus;

use boot_protocol::NodeId;
use gpui::{AnyView, App, AppContext as _, Entity, Render, Window};
use gpui_kit::assets::IconName;
use strum::VariantArray;

use crate::capitalized;
use crate::connection::Connection;

/// Every page, in the order of the sidebar. An area without a page is not
/// shown.
pub const PAGES: &[Page] = &[
    Page {
        name: "ECUs",
        icon: IconName::Cpu,
        area: Area::Car,
        ecu: None,
        open: |connection, _, cx| Page::view(cx, ecus::Ecus(connection)),
    },
    Page {
        name: "Traffic",
        icon: IconName::Network,
        area: Area::Bus,
        ecu: None,
        open: |connection, _, cx| Page::view(cx, bus::Bus(connection)),
    },
];

/// A page that the sidebar leads to.
pub struct Page {
    pub name: &'static str,
    pub icon: IconName,
    pub area: Area,
    /// The ECU that the page is about. The sidebar has it as a heading.
    pub ecu: Option<NodeId>,
    /// Makes the page when the user opens it for the first time. It lives until
    /// the connection ends.
    pub open: fn(Entity<Connection>, &mut Window, &mut App) -> AnyView,
}

impl Page {
    /// For [`Self::open`].
    pub fn view<V: Render>(cx: &mut App, view: V) -> AnyView {
        cx.new(|_| view).into()
    }

    pub fn ecu_name(&self) -> Option<String> {
        Some(capitalized(self.ecu?.name()?))
    }

    /// With the name of its ECU, such as "Front BMS / Parameters".
    pub fn title(&self) -> String {
        match self.ecu_name() {
            Some(ecu) => format!("{ecu} / {}", self.name),
            None => self.name.into(),
        }
    }
}

/// A group of pages with an icon at the edge of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, VariantArray)]
pub enum Area {
    Car,
    Drive,
    Batteries,
    Faults,
    Bus,
}

impl Area {
    pub fn name(self) -> &'static str {
        match self {
            Self::Car => "Car",
            Self::Drive => "Drive",
            Self::Batteries => "Batteries",
            Self::Faults => "Faults",
            Self::Bus => "Bus",
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            Self::Car => IconName::Car,
            Self::Drive => IconName::Gauge,
            Self::Batteries => IconName::BatteryMedium,
            Self::Faults => IconName::TriangleAlert,
            Self::Bus => IconName::Network,
        }
    }
}
