//! The add-on notice pipe is a Windows named pipe; on Linux stage 1 there is no server and no notice arrives.

use super::notice::Notice;

pub struct Server {
    _private: (),
}

pub struct Request {
    notice: Notice,
}

impl Request {
    pub fn accept(self) -> Option<Notice> {
        None
    }
}

/// Starts serving add-on notices. None on Linux in stage 1.
pub fn serve(_post: impl FnMut(Request) + Send + 'static) -> Option<Server> {
    None
}
