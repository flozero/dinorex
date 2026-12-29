//! Fonts and icons, built into the program.

use crate::program_tile::Layer;
use crate::{Glyph, Icon};
use anyhow::Result;
use gpui::{AssetSource, SharedString};
use std::borrow::Cow;

/// Give it to `Application::with_assets`.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let svg = Icon::load(path)
            .or_else(|| Glyph::load(path))
            .or_else(|| Layer::load(path));
        Ok(svg.map(Cow::Borrowed))
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

macro_rules! font {
    ($path:literal) => {
        Cow::Borrowed(include_bytes!(concat!("../assets/fonts/", $path)).as_slice())
    };
}

pub(crate) fn fonts() -> Vec<Cow<'static, [u8]>> {
    vec![
        font!("inter/Inter-Regular.ttf"),
        font!("inter/Inter-Medium.ttf"),
        font!("inter/Inter-SemiBold.ttf"),
        font!("inter/Inter-Bold.ttf"),
        font!("jetbrains-mono/JetBrainsMono-Regular.ttf"),
        font!("jetbrains-mono/JetBrainsMono-Bold.ttf"),
        font!("jetbrains-mono/JetBrainsMono-Italic.ttf"),
        font!("jetbrains-mono/JetBrainsMono-BoldItalic.ttf"),
    ]
}
