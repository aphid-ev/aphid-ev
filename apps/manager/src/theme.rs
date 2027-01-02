//! The colours, the fonts and the icons of the window. They are those of the
//! site, and `assets/theme.json` has all the colours. A light theme would be a
//! second one in that file.

use std::borrow::Cow;
use std::rc::Rc;

use gpui::{App, AssetSource, Result, SharedString};
use gpui_kit::assets::icon_assets;
use gpui_kit::component::{Theme, ThemeMode, ThemeSet};

/// The font of the big headings. The theme has the other fonts.
pub const DISPLAY_FONT: &str = "Bitter";

pub const LOGO: &str = "logo.png";

const FONTS: [&[u8]; 4] = [
    include_bytes!("../assets/fonts/Bitter-ExtraBold.ttf"),
    include_bytes!("../assets/fonts/WorkSans-Regular.ttf"),
    include_bytes!("../assets/fonts/WorkSans-SemiBold.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"),
];

// Icons of the pages that the toolkit does not draw itself.
icon_assets!(
    PageIcons,
    [
        Activity,
        Cable,
        Car,
        CircleArrowUp,
        CircleDot,
        CircleStop,
        EqualNot,
        Gauge,
        Lock,
        Pencil,
        RotateCcw,
        SlidersHorizontal,
        Unplug,
        X
    ]
);

/// The pictures of the window, for `Application::with_assets`.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == LOGO {
            return Ok(Some(Cow::Borrowed(include_bytes!("../assets/logo.png"))));
        }

        match PageIcons.load(path)? {
            Some(icon) => Ok(Some(icon)),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut names = PageIcons.list(path)?;
        names.extend(gpui_kit::assets::Assets.list(path)?);
        Ok(names)
    }
}

/// Uses the dark theme, whatever the system has.
pub(crate) fn apply(cx: &mut App) {
    // Without its fonts the window still works, with those of the system.
    if let Err(error) = cx.text_system().add_fonts(FONTS.map(Cow::Borrowed).into()) {
        eprintln!("manager: could not load the fonts: {error:#}");
    }

    let themes: ThemeSet = serde_json::from_str(include_str!("../assets/theme.json"))
        .expect("the theme in the program is valid");
    let dark = themes
        .themes
        .into_iter()
        .find(|theme| theme.mode == ThemeMode::Dark)
        .expect("the program has a dark theme");

    Theme::update(cx, |theme| theme.dark_theme = Rc::new(dark));
    Theme::change(ThemeMode::Dark, None, cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::Area;
    use gpui::{TestAppContext, rgb};
    use gpui_kit::component::ActiveTheme as _;
    use strum::VariantArray as _;

    #[gpui::test]
    fn the_window_has_the_colours_of_the_site(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init(cx);

            let theme = cx.theme();
            assert!(theme.is_dark());
            assert_eq!(theme.background, rgb(0x1A1614).into());
            assert_eq!(theme.primary, rgb(0x7BAE5F).into());
            assert_eq!(theme.font_family, "Work Sans");
        });
    }

    #[test]
    fn the_program_has_every_picture_it_draws() {
        for path in Area::VARIANTS.iter().map(|area| area.icon().path()) {
            assert!(Assets.load(&path).unwrap().is_some(), "{path}");
        }
        assert!(Assets.load(LOGO).unwrap().is_some());
    }
}
