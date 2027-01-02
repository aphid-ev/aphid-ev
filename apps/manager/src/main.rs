use manager::connection::Connection;
use manager::pages::PAGES;
use manager::theme::Assets;
use manager::window::{self, MainWindow};
use manager_core::simulation::Simulation;

use gpui::AppContext as _;

fn main() {
    gpui_kit::application().with_assets(Assets).run(|cx| {
        manager::init(cx);

        let connection = cx.new(|cx| {
            let mut connection = Connection::new(Simulation::default(), cx);
            connection.watch_interface(cx);
            connection
        });
        window::open("Aphid EV manager", cx, |window, cx| {
            MainWindow::new(connection, PAGES, window, cx)
        });
    });
}
