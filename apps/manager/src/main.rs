use manager::window::{self, MainWindow};

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            manager::init(cx);
            window::open("Aphid EV manager", cx, |_, _| MainWindow);
        });
}
