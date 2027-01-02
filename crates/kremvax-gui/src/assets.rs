//! The icons. GPUI Kit's own set holds only those its components draw, and
//! an icon that isn't in the program draws nothing at all, so the others
//! Kremvax uses are added to it here.

use std::borrow::Cow;

use gpui_kit::assets::icon_assets;
use gpui_kit::{AssetSource, Result, SharedString};

icon_assets!(Extra, [Clock]);

/// GPUI Kit's icons and Kremvax's own.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match Extra.load(path)? {
            Some(icon) => Ok(Some(icon)),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(Extra.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::IconName;

    use super::Assets;

    #[test]
    fn our_icons_and_gpui_kits_are_there() {
        let all = Assets.list("icons/").unwrap();
        for icon in [IconName::Clock, IconName::Inbox, IconName::Heart] {
            let path = icon.path();
            let svg = Assets.load(&path).unwrap();
            assert!(svg.is_some_and(|svg| svg.starts_with(b"<svg")), "{path}");
            assert!(all.contains(&path), "{path}");
        }
        assert!(all.is_sorted());
    }
}
