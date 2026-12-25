//! The signed-in user's picture/name: no account picture source on Linux in stage 1.

use crate::thumbs::Bgra;

pub const SIZES: [u32; 11] = [32, 40, 48, 64, 96, 192, 208, 240, 424, 448, 1080];

pub fn key_path(sid: &str) -> String {
    format!("Software\\Microsoft\\Windows\\CurrentVersion\\AccountPicture\\{sid}")
}

pub fn value_name(size: u32) -> String {
    format!("Image{size}")
}

pub fn order(available: &[u32], want: u32) -> Vec<u32> {
    let mut v: Vec<u32> = available.iter().copied().filter(|&s| s >= want).collect();
    v.sort_unstable();
    v
}

pub fn is_picture_name(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".jpg") || lower.ends_with(".jpeg") || lower.ends_with(".png") || lower.ends_with(".bmp")
}

pub fn square_crop(w: u32, h: u32) -> (u32, u32, u32) {
    let side = w.min(h);
    ((w - side) / 2, (h - side) / 2, side)
}

pub fn decode_square(_bytes: &[u8], _px: u32) -> Option<Bgra> {
    None
}

pub fn current_sid() -> Option<String> {
    None
}

pub fn account_picture(_px: u32) -> Option<Bgra> {
    None
}
