//! `ROCKSTCHE_FULL_REFLECTIONS=1`: ray-traced reflections on the full grid at every quality level.
//! The title traces them on half the grid below its Ultra; its quality table says so in three
//! words a level. Nothing else of Ultra's comes with it.
//! Adapted from another port of the same code, GPL-3.

const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const TABLE: usize = 0x06b4_d760;
const ROW: usize = 0x100;
const SIZE: usize = ROW * 4;
const HALF_GRID: usize = 0x20;
const HALF: [u8; 12] = [1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0];
const FULL: [u8; 12] = [0; 12];

/// The places in the table to change; none if a level is not as shipped.
fn half_grids(table: &[u8]) -> Option<[usize; 3]> {
    let at = |row: usize| row * ROW + HALF_GRID;
    let is = |row: usize, grid: [u8; 12]| table.get(at(row)..at(row) + grid.len()) == Some(&grid[..]);
    ((0..3).all(|row| is(row, HALF)) && is(3, FULL)).then_some([at(0), at(1), at(2)])
}

/// # Safety
/// `base` is the title's mapped image with the hash `hash`; none of its threads runs yet.
pub(super) unsafe fn full(hash: &str, base: usize) {
    if !std::env::var("ROCKSTCHE_FULL_REFLECTIONS").is_ok_and(|v| v.trim() == "1") {
        return;
    }
    if hash != BUILD {
        tracing::warn!("reflections: full detail is not known for this game version");
        return;
    }
    let start = base + TABLE;
    // SAFETY: the table is in the image, by contract; nothing writes it.
    let Some(places) = half_grids(unsafe { std::slice::from_raw_parts(start as *const u8, SIZE) }) else {
        tracing::warn!("reflections: unrecognized quality table, left as it is");
        return;
    };
    // SAFETY: as above.
    match places.iter().try_for_each(|at| unsafe { rockstche_loader::patch(start + at, &HALF, &FULL) }) {
        Ok(()) => tracing::info!("reflections: full detail at every quality level"),
        Err(e) => tracing::warn!("reflections: full detail not set at every level: {e}"),
    }
}
