//! The work counted while a solid is read and written. Nothing is held to it: the count is
//! reported with a part (an assembly's `parts[].work`), as what SolidCraft's own time for a
//! solid goes with where its size does not tell it.

thread_local! {
    /// Spline work done since [`start`].
    static WORK: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Counts `units` of work on spline surfaces and curves (one unit: one control point weighed
/// into a point of a net, or one grid point looked at for the nearest). Testing the vertices
/// and edges of faces against their nets is what the reading of a stored solid costs on parts
/// with many such faces, whatever their size.
pub fn spend(units: usize) {
    WORK.with(|w| w.set(w.get().saturating_add(units as u64)));
}

/// The work counted since [`start`].
pub fn spent() -> u64 {
    WORK.with(|w| w.get())
}

/// Starts the count again (before a part is read).
pub fn start() {
    WORK.with(|w| w.set(0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_is_counted_from_the_start() {
        start();
        spend(3);
        spend(4);
        assert_eq!(spent(), 7);
        start();
        assert_eq!(spent(), 0);
    }
}
