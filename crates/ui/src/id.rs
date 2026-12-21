//! UI item identities (the original's `const void *pId`).

use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The identity of a UI item: what the original passes as `const void *pId`
/// (hot item, active item, popup id, tooltip id, scroll region).
///
/// The original uses addresses of objects that never move (statics and
/// members). Rust values move, so the widget state types of this crate
/// ([`crate::ButtonContainer`], [`crate::LineInput`],
/// [`crate::ScrollRegion`], the popup contexts, ...) each carry a
/// [`UiId::new_unique`] identity made when they are created. For an id tied
/// to a place that does not move (a config variable, a static),
/// [`UiId::of`] takes its address like the original.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UiId(NonZeroUsize);

/// Unique ids have the top bit set, which no user-space address has.
const UNIQUE_BIT: usize = 1 << (usize::BITS - 1);

impl UiId {
    /// A fresh identity, different from every other unique id and every
    /// address id.
    pub fn new_unique() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        UiId(NonZeroUsize::new(n | UNIQUE_BIT).expect("nonzero"))
    }

    /// The address of `value`, like `&Value` in the original. The value must
    /// not move while it is used as an id (a static, a boxed field).
    pub fn of<T: ?Sized>(value: &T) -> Self {
        let addr = (value as *const T).cast::<u8>() as usize;
        UiId(NonZeroUsize::new(addr).expect("references are never null"))
    }

    /// The raw value (for debugging and tests).
    pub fn get(self) -> usize {
        self.0.get()
    }
}

/// `CButtonContainer`: an object whose only purpose is a unique id.
#[derive(Debug, PartialEq, Eq)]
pub struct ButtonContainer(UiId);

impl Default for ButtonContainer {
    fn default() -> Self {
        ButtonContainer(UiId::new_unique())
    }
}

impl ButtonContainer {
    pub fn new() -> Self {
        Self::default()
    }
    /// The id the button logic uses (the container's address upstream).
    pub fn id(&self) -> UiId {
        self.0
    }
}
