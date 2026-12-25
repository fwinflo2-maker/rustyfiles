//! The drag ghost (the small picture that follows the pointer while a launcher or icon is carried): no floating window on Linux in
//! stage 1, so [`Ghost::show`] gives `None` and the caller draws no ghost.

/// A floating drag picture. Never created on Linux in stage 1.
pub struct Ghost {
    _private: (),
}

impl Ghost {
    /// Shows the drag picture at `at`. None on Linux: there is no ghost window yet.
    pub fn show(_bgra: &[u8], _w: u32, _h: u32, _at: (i32, i32)) -> Option<Ghost> {
        None
    }

    /// Moves the picture. No-op: no ghost was created.
    pub fn move_to(&self, _at: (i32, i32)) {}
}
