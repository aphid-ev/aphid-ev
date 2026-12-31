use core::cell::Cell;

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;

/// What the receiving tasks leave for the next step. The binary keeps it in
/// a `static`, which the tasks and the step loop share.
///
/// `T` holds a slot for each kind of message, and its default is empty.
pub struct Mailbox<T>(Mutex<CriticalSectionRawMutex, Cell<Option<T>>>);

impl<T: Default> Mailbox<T> {
    pub const fn new() -> Self {
        Self(Mutex::new(Cell::new(None)))
    }

    /// Takes what has arrived since the last call and leaves the mailbox
    /// empty.
    pub fn take(&self) -> T {
        self.0.lock(Cell::take).unwrap_or_default()
    }

    /// Adds what has arrived. `message` puts it in its slot, where it
    /// replaces an older one.
    pub fn put(&self, message: impl FnOnce(&mut T)) {
        self.0.lock(|cell| {
            let mut content = cell.take().unwrap_or_default();
            message(&mut content);
            cell.set(Some(content));
        });
    }
}

impl<T: Default> Default for Mailbox<T> {
    fn default() -> Self {
        Self::new()
    }
}
