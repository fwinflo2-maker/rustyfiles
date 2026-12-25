//! Linux dock icon helpers: freedesktop icon lookup lives in [`super::iconload`]; this keeps the shared resampling/API names.

use super::model::IconSource;
use crate::thumbs::Bgra;

/// What to ask the desktop's icon theme for when `px` is wanted (kept for parity with the Windows helper).
pub fn request_size(px: u32) -> u32 {
    [32u32, 48, 64, 96, 128, 256].into_iter().find(|&s| s >= px).unwrap_or(256)
}

/// The icon for `src`, `px` x `px`, straight BGRA with alpha, fitted and centred on transparent pixels.
pub fn icon_bgra(src: &IconSource, px: u32) -> anyhow::Result<Bgra> {
    super::iconload::load_one(std::slice::from_ref(src), px)
}

/// Scales `img` to fit into a `px` x `px` square, centred on transparent pixels.
pub fn fit_square(img: &Bgra, px: u32) -> Bgra {
    super::resample::square(img, px)
}

/// Loads the first icon of `srcs` (in chain order) that the desktop theme can give.
pub fn icon_bgra_chain(srcs: &[IconSource], px: u32) -> anyhow::Result<Bgra> {
    let mut first_error = None;
    for src in srcs {
        match super::iconload::load_one(std::slice::from_ref(src), px) {
            Ok(bgra) => return Ok(bgra),
            Err(e) => {
                first_error.get_or_insert(e);
            }
        }
    }
    Err(first_error.unwrap_or_else(|| anyhow::anyhow!("no icon source")))
}

/// The bitmap as RGBA bytes (the reverse of the dock's BGRA byte order).
pub fn to_rgba(b: &Bgra) -> Vec<u8> {
    let mut v = b.data.clone();
    for p in v.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    v
}

/// The icon handle of a window set by its own program (`WM_GETICON`). None on Linux in stage 1: no window icons are asked for.
pub(super) fn asked_icon(_hwnd: isize) -> Option<isize> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bgra_to_rgba_swaps_the_outer_bytes() {
        let b = Bgra { width: 1, height: 1, data: vec![1, 2, 3, 4] };
        assert_eq!(to_rgba(&b), vec![3, 2, 1, 4]);
    }

    #[test]
    fn an_empty_chain_is_an_error() {
        assert!(icon_bgra_chain(&[], 44).is_err());
        assert!(icon_bgra(&IconSource::Window(0), 44).is_err());
    }

    #[test]
    fn request_sizes_are_the_next_size_up() {
        assert_eq!(request_size(16), 32);
        assert_eq!(request_size(44), 48);
        assert_eq!(request_size(56), 64);
        assert_eq!(request_size(84), 96);
        assert_eq!(request_size(500), 256);
    }
}
