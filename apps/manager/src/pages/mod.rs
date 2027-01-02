//! The pages of the window. [`PAGES`] is the one place to add a page to.

mod bus;
mod ecus;
mod firmware;
mod parameters;

use boot_protocol::NodeId;
use gpui::{
    AnyView, App, AppContext as _, Div, Entity, InteractiveElement as _, Render, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, div,
};
use gpui_kit::assets::IconName;
use strum::VariantArray;

use self::firmware::FirmwareUpdate;
use self::parameters::Parameters;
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
        name: "Firmware",
        icon: IconName::CircleArrowUp,
        area: Area::Car,
        ecu: None,
        open: |connection, _, cx| Page::view(cx, FirmwareUpdate::new(connection)),
    },
    // One for each ECU that has a table of parameters.
    Page {
        name: "Parameters",
        icon: IconName::SlidersHorizontal,
        area: Area::Car,
        ecu: Some(NodeId::VCM),
        open: |connection, window, cx| Parameters::open(NodeId::VCM, connection, window, cx),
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

    /// The part of a page that scrolls. A page fills the space that it gets, so
    /// that it can have something below this.
    fn body() -> Stateful<Div> {
        div().id("page").size_full().overflow_y_scroll().p_5()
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

#[cfg(test)]
mod tests {
    use super::*;
    use manager_core::table::EcuTable;

    #[test]
    fn every_ecu_with_parameters_has_a_page_for_them() {
        let with_table = (0..=u8::MAX)
            .map_while(NodeId::new)
            .filter(|node| node.ecu().and_then(EcuTable::of).is_some());

        for node in with_table {
            let has_page = PAGES
                .iter()
                .any(|page| page.name == "Parameters" && page.ecu == Some(node));
            assert!(has_page, "{node:?}");
        }
    }
}
