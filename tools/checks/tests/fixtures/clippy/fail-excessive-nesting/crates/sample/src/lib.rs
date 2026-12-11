//! Sample crate nested deeper than four blocks.

/// Measures how many thresholds a value passes, one inside the other.
#[must_use]
pub fn depth(value: u32) -> u32 {
    let mut depth = 0;
    if value > 0 {
        depth += 1;
        if value > 1 {
            depth += 1;
            if value > 2 {
                depth += 1;
                if value > 3 {
                    depth += 1;
                    if value > 4 {
                        depth += 1;
                        if value > 5 {
                            depth += 1;
                        }
                    }
                }
            }
        }
    }
    depth
}
