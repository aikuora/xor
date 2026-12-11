//! Sample crate with the same block in two source files.

mod blend;

/// Scrambles a seed.
#[must_use]
pub fn mix(seed: u64) -> u64 {
    let mut state = seed;
    state ^= state.rotate_left(13);
    state = state.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    state ^= state.rotate_right(7);
    state = state.wrapping_add(0x6A09_E667_F3BC_C909);
    state ^= state.rotate_left(17);
    state = state.wrapping_mul(0xBB67_AE85_84CA_A73B);
    state ^= state.rotate_right(11);
    state = state.wrapping_add(0x3C6E_F372_FE94_F82B);
    state ^= state.rotate_left(29);
    state = state.wrapping_mul(0xA54F_F53A_5F1D_36F1);
    state ^= state.rotate_right(19);
    state
}
