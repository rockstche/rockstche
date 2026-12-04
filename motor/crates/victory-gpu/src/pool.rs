//! Host memory for the textures the title fills, and for their staging
//! buffers, cut from blocks made once.
//!
//! Each such texture had an allocation of its own and its staging buffer
//! another. On an RX 7900 XTX an allocation takes about 310 microseconds
//! whatever its size, on one thread (`texture::allocation_costs`), and a
//! texture cut from a block 6: the pass that makes the textures shaders
//! pick by index (`draw.rs` `heap_textures`) got through 350-500 of the
//! 24,000 queued when the world loads in each of its 250 ms turns, some
//! forty seconds of a world without its textures.
//! `VICTORY_TEXTURE_POOL=0` makes every one an allocation of its own again.
//!
//! A piece given back is used again only two seconds later (nothing the card
//! was told before that is still running: Windows resets a card that takes
//! that long over one submission), and by then no list names it (the owners' rule, as for allocations of their own): a
//! texture's piece comes back when the last reference to the host texture
//! goes (an object of ours the texture holds says so), a staging buffer's
//! when the last list that recorded its copy is reset.

use std::collections::{BTreeMap, VecDeque};
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{GUID, HRESULT, IUnknown, Interface};

/// Bytes of a block; pieces of more than half of one are not pooled (with
/// blocks made ahead, [`ahead`]: of more than one).
const BLOCK: u64 = 64 << 20;
/// Blocks with nothing in them that are kept.
const SPARE: usize = 2;
/// The same while the card has room ([`room`]): 4 GiB of them.
const SPARE_KEPT: usize = 64;
/// The same of blocks of staging buffers, which are the PC's memory: run
/// crash-1 held 5.2 GB of them.
const STAGING_KEPT: usize = 8;
/// How many are kept now.
static SPARES: AtomicUsize = AtomicUsize::new(SPARE);

/// `VICTORY_POOL_RECLAIM`: sweep empty 64 MiB texture blocks as soon as VRAM
/// reaches 85 % of budget (even without `VICTORY_RESIDENCY=1`; `0`: as before;
/// on by default).
pub(crate) fn reclaim_on() -> bool {
    #[cfg(feature = "diagnostics")]
    if let Some(on) = crate::ab::pick("VICTORY_POOL_RECLAIM") {
        return on;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_POOL_RECLAIM").is_none_or(|v| v != "0"))
}

/// Blocks of textures emptied at once ([`Pool::drain`]): 512 MiB.
const DRAIN_MOST: usize = 8;
/// A block is emptied only with a quarter of it in use or less.
const DRAIN_FILL: u64 = BLOCK / 4;
/// Nor while the blocks in use hold less room than this: room for the
/// textures to come stays.
const DRAIN_SLACK: u64 = 512 << 20;
/// How long a texture of a block being emptied goes unused before its copy
/// is let go (`crate::resource::let_go_idle`): the next use makes it again
/// from title memory, in another block.
pub(crate) const DRAIN_IDLE_MS: u64 = 20_000;
/// A block of which nothing went for this long holds textures in use: it is
/// left alone for [`DRAIN_SKIP_MS`].
const DRAIN_STUCK_MS: u64 = 60_000;
const DRAIN_SKIP_MS: u64 = 300_000;
/// Nor is a block emptied in its first minute: it is still being filled.
const DRAIN_YOUNG_MS: u64 = 60_000;
/// Points under the line of the windows' card memory at which the blocks
/// start to be emptied, while windows lie in the PC's memory.
const DRAIN_UNDER: u64 = 3;
/// Whether a block is being emptied ([`Pool::drain`]).
static DRAINING_ANY: AtomicBool = AtomicBool::new(false);
/// Since the start: copies let go from blocks being emptied, and their bytes
/// (`crate::resource::let_go_idle`).
pub(crate) static DRAIN_LET_GO: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// `VICTORY_POOL_DRAIN`: texture blocks a quarter full or less are emptied
/// while the card is past its line (`0`: never, as before).
///
/// The textures let go as they idle leave holes all over the blocks: on
/// 2026-12-03, 30 minutes in, 92 blocks (5.9 GB) held 2.3 GB of room, 29 of
/// them under a quarter full (1.6 GB free), and not one came back empty. The
/// textures' own count takes that room as free ([`texture_room`]), the card
/// does not: it stood at 90 % of its budget, past the windows' lines, and
/// 1.5-2.5 GB of windows lay in the PC's memory. A block being emptied gets
/// no new piece while others have room, and its textures not used for
/// [`DRAIN_IDLE_MS`] are let go: it comes back whole, and the card has the
/// room the textures' count already gave it.
///
/// Off by default (`VICTORY_POOL_DRAIN=1`: on): in its one play (session
/// `170455`, 2026-12-03) the blocks being emptied kept their pieces from the
/// textures to come, so new blocks were made for them instead (92 -> 110,
/// 7 GB), the card went past its budget (14.6 of 14.3 GB) and 4-5.4 GB of
/// windows went to the PC's memory; frames over 50 ms tripled (2,458 ->
/// 7,543). Half of the blocks picked held textures in use (slots name
/// them): only 4 of 24 came back empty, 156 MB of copies let go.
pub(crate) fn drain_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_POOL_DRAIN").is_some_and(|v| v == "1"))
}

/// Whether the card is past the line where blocks are emptied: the
/// textures' own (`keep_pct` of its budget), or a little under the windows'
/// while windows lie in the PC's memory and could go to the card.
fn drain_past(budget: u64, used: u64, keep_pct: u64) -> bool {
    let over = |pct: u64| u128::from(used) * 100 >= u128::from(budget) * u128::from(pct);
    budget > 0
        && (over(keep_pct)
            || (crate::shadow::windows_open_line().is_some_and(|line| over(line.saturating_sub(DRAIN_UNDER)))
                && crate::shadow::shared_window_bytes() >= 64 << 20))
}

/// The texture copies of the blocks being emptied (their host textures'
/// pointers); empty while none is.
pub(crate) fn draining_textures() -> std::collections::HashSet<usize> {
    if !DRAINING_ANY.load(Ordering::Relaxed) {
        return std::collections::HashSet::new();
    }
    let pool = lock(&TEXTURES);
    pool.blocks.iter().flatten().filter(|b| b.draining).flat_map(|b| b.textures.iter().copied()).collect()
}

/// Every 15 s once a block was picked to be emptied: what came of it.
fn drain_said(pool: &Pool<ID3D12Heap>, tick: u64, draining: usize) {
    static LAST: AtomicU64 = AtomicU64::new(0);
    if pool.drain_picked == 0 || tick.saturating_sub(LAST.load(Ordering::Relaxed)) < 15_000 {
        return;
    }
    LAST.store(tick, Ordering::Relaxed);
    tracing::info!(
        draining,
        picked = pool.drain_picked,
        emptied = pool.drain_emptied,
        left_in_use = pool.drain_stuck,
        cut_for_want_of_room = pool.drain_fallback,
        copies_let_go = DRAIN_LET_GO[0].load(Ordering::Relaxed),
        let_go_mb = DRAIN_LET_GO[1].load(Ordering::Relaxed) >> 20,
        blocks = pool.blocks(),
        "texture blocks emptied for the card's room"
    );
}

/// Sets the empty texture block limit and sweeps idle upload memory once a second.
pub(crate) fn room(memory: Option<[u64; 4]>, host_pressure: bool) {
    let residency = crate::residency::on();
    let keep_textures = crate::host::keep_freed() && !(residency && host_pressure);
    let policy = crate::residency::vram_policy();
    let mut limit = spares_for(memory, keep_textures, policy.pool_reclaim_percent, policy.pool_spare_kept);
    // While blocks are emptied, those that come back are let go, not kept.
    if DRAINING_ANY.load(Ordering::Relaxed) {
        limit = limit.min(SPARE);
    }
    SPARES.store(limit, Ordering::Relaxed);
    let tick = now();
    let past = drain_on() && memory.is_some_and(|[budget, used, ..]| drain_past(budget, used, policy.texture_keep_percent));
    if let Ok(mut pool) = TEXTURES.try_lock() {
        if residency || (reclaim_on() && limit < policy.pool_spare_kept) {
            pool.reclaim(tick, limit, true);
        }
        let draining = pool.drain(tick, past);
        DRAINING_ANY.store(draining > 0, Ordering::Relaxed);
        drain_said(&pool, tick, draining);
    }
    if let Ok(mut pool) = STAGING.try_lock() {
        let staging_limit = staging_spares(limit, host_pressure, crate::residency::critical_commit());
        pool.reclaim(tick, staging_limit, true);
    }
    census(tick);
}

fn staging_spares(limit: usize, host_pressure: bool, critical_commit: bool) -> usize {
    if critical_commit {
        0
    } else if host_pressure {
        limit.min(1)
    } else if crate::residency::limited_host_ram() {
        limit.min(4)
    } else {
        limit
    }
}

fn spares_for(memory: Option<[u64; 4]>, keep: bool, reclaim_pct: u64, spare_kept: usize) -> usize {
    match memory {
        Some([budget, used, ..]) if keep && u128::from(used) * 100 < u128::from(budget) * u128::from(reclaim_pct) => {
            spare_kept.min(SPARE_KEPT)
        }
        _ => SPARE,
    }
}

#[cfg(test)]
fn spares(memory: Option<[u64; 4]>, keep: bool) -> usize {
    spares_for(memory, keep, 85, SPARE_KEPT)
}

/// Milliseconds until a piece given back is used again. (It was three
/// frames, a tenth of a second while the title shows a loading screen at 30
/// a second, with up to 18 submissions in the air.)
const REST: u64 = 2500;
const STAGING_REST: u64 = 250;

fn now() -> u64 {
    crate::host::now_ms()
}

pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_TEXTURE_POOL").is_none_or(|v| v != "0"))
}

/// How many blocks of textures are made ahead, so that one has been there
/// for a while when its first piece is taken (`VICTORY_RIPE_BLOCKS`, 12;
/// 0: none, and new blocks are used at once, as before).
///
/// A page fault of lists already on the card, in a texture made the same
/// tenth of a second as the first piece of a block made for it, lost the
/// device in runs n08 and n11 (2026-11-25): the title gives a slot that
/// those lists read by index a new texture. Why the card does not have the
/// new block's addresses yet is not known (n11 waited for `MakeResident`;
/// `indirect::tests::new_blocks_under_readers` never loses it). A block that
/// every submission begun before its making has left behind ([`Ripe`]) has
/// no such lists: pieces are cut from those first.
fn ahead() -> usize {
    static AHEAD: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *AHEAD.get_or_init(|| std::env::var("VICTORY_RIPE_BLOCKS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(12))
}

/// Submissions begun and finished ([`crate::host::submissions`]), and how
/// many blocks to make ahead (0: every block is ripe at once).
#[derive(Clone, Copy)]
struct Ripe {
    started: u64,
    finished: u64,
    ahead: usize,
}

impl Ripe {
    const ALL: Ripe = Ripe { started: 0, finished: 0, ahead: 0 };

    fn now() -> Ripe {
        let (started, finished) = crate::host::submissions();
        // Not more than are kept ([`room`]): they would go and be made again.
        Ripe { started, finished, ahead: ahead().min(SPARES.load(Ordering::Relaxed)) }
    }

    fn is<B>(self, block: &Block<B>) -> bool {
        self.ahead == 0 || block.made <= self.finished
    }
}

/// Pieces cut from blocks that were not ripe, for want of a ripe one.
static UNRIPE: AtomicU64 = AtomicU64::new(0);

/// The free ranges of a block: start and length, never two that touch.
struct Ranges(BTreeMap<u64, u64>);

impl Ranges {
    fn new(size: u64) -> Ranges {
        Ranges(BTreeMap::from([(0, size)]))
    }

    /// The lowest place for `len` bytes at a multiple of `align`.
    #[cfg(test)]
    fn take(&mut self, len: u64, align: u64) -> Option<u64> {
        let (start, size, at) = self.0.iter().find_map(|(&start, &size)| {
            let at = start.next_multiple_of(align);
            (at + len <= start + size).then_some((start, size, at))
        })?;
        self.0.remove(&start);
        if at > start {
            self.0.insert(start, at - start);
        }
        if at + len < start + size {
            self.0.insert(at + len, start + size - at - len);
        }
        Some(at)
    }

    /// Smallest-sufficient free span for `len` bytes at a multiple of `align`
    /// (best-fit, tie-breaking by lowest offset). Reduces internal block
    /// fragmentation so low-occupancy tail blocks drain to empty and return
    /// physical VRAM to WDDM.
    fn take_best_fit(&mut self, len: u64, align: u64) -> Option<u64> {
        let mut best: Option<(u64, u64, u64)> = None;
        for (&start, &size) in &self.0 {
            let at = start.next_multiple_of(align);
            if at + len <= start + size && best.is_none_or(|(_, best_size, _)| size < best_size) {
                best = Some((start, size, at));
            }
        }
        let (start, size, at) = best?;
        self.0.remove(&start);
        if at > start {
            self.0.insert(start, at - start);
        }
        if at + len < start + size {
            self.0.insert(at + len, start + size - at - len);
        }
        Some(at)
    }

    fn give(&mut self, mut start: u64, mut len: u64) {
        if let Some((&before, &size)) = self.0.range(..start).next_back()
            && before + size == start
        {
            self.0.remove(&before);
            (start, len) = (before, len + size);
        }
        if let Some(size) = self.0.remove(&(start + len)) {
            len += size;
        }
        self.0.insert(start, len);
    }

    fn whole(&self, size: u64) -> bool {
        self.0.get(&0) == Some(&size)
    }
}

/// A part of a block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Piece {
    block: usize,
    start: u64,
    len: u64,
}

struct Block<B> {
    memory: B,
    free: Ranges,
    /// Total free bytes currently available in `free` (excluding resting pieces).
    free_bytes: u64,
    /// The end of the highest piece ever taken: above it the memory is as
    /// it was made (zeros).
    used_to: u64,
    /// The newest submission begun when it was made ([`Ripe`]).
    made: u64,
    /// The size class of the pieces it holds ([`class_of`]), set by the
    /// piece taken while it was empty.
    class: u8,
    /// When that was (ms).
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    since: u64,
    /// When it was made, by the pool's clock (ms).
    born: u64,
    /// Being emptied ([`Pool::drain`]): no piece is cut from it while
    /// another block has room.
    draining: bool,
    /// Its free bytes when something last went from it while it was being
    /// emptied, and when that was.
    drain_seen: u64,
    drain_moved_at: u64,
    /// Not emptied again before this time (ms): its textures were in use.
    drain_skip_until: u64,
    /// The host textures placed in it (their pointers), for emptying it.
    textures: Vec<usize>,
}

struct Pool<B> {
    /// `None`: a block let go, its place to be used again.
    blocks: Vec<Option<Block<B>>>,
    /// Pieces given back, and when each may be used again.
    resting: VecDeque<(u64, Piece)>,
    /// Bytes reserved by pieces, including those still resting after release.
    unavailable: u64,
    /// The empty blocks it was last told to keep, and the most it keeps.
    spare: usize,
    most: usize,
    /// No new block is asked for before this time after one was refused
    /// ([`Pool::grow`]).
    retry_growth_at: u64,
    rest: u64,
    /// Since the start: new blocks made for a piece, and of them those made
    /// while the blocks there held as many free bytes as the piece, or more
    /// (room cut up into holes too small, or blocks not ripe yet).
    grew: u64,
    grew_with_room: u64,
    /// Blocks made ahead ([`ahead`]) since the start.
    grew_ahead: u64,
    /// Whether pieces of different size classes keep to blocks of their own
    /// ([`class_of`]).
    classes: bool,
    /// Since the start: pieces put in a block of another class because no
    /// block of theirs had room and no new block could be made.
    mixed: u64,
    /// Whether blocks being emptied may be cut from ([`Pool::cut`]): only
    /// when no other block has room and no new one can be made.
    use_draining: bool,
    /// Since the start: blocks picked to be emptied, those that came back
    /// empty, those left because their textures were in use, and pieces cut
    /// from one being emptied for want of any other room.
    drain_picked: u64,
    drain_emptied: u64,
    drain_stuck: u64,
    drain_fallback: u64,
}

/// The size class of a texture piece: up to 64 KiB, up to 1 MiB, more.
///
/// Mixed in one block, the small pieces (~70,000 of up to 64 KiB alive in a
/// play, 1 GB) fill the holes the big ones leave (4-64 MiB), and the holes
/// they leave in turn are too small for the next big one: on 2026-12-03 the
/// blocks held 1.0-1.3 GB free in holes while new blocks kept being made
/// (3.7 -> 6.9 GB), and almost no block ever came back empty. Kept apart, a
/// hole is the size of what may fill it, and a block whose textures went
/// idle together comes back whole (`VICTORY_POOL_CLASSES=0`: mixed, as before).
///
/// A dense blue fog full of white dots in a gym interior by day was first
/// blamed on this; it came back with it off, with no texture pool at all
/// (`VICTORY_TEXTURE_POOL=0`), and not at night: the daylight through the
/// windows, not the pool (2026-12-03).
fn class_of(len: u64) -> u8 {
    if len <= 64 << 10 {
        0
    } else if len <= 1 << 20 {
        1
    } else {
        2
    }
}

fn classes_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    cfg!(test) || *ON.get_or_init(|| std::env::var_os("VICTORY_POOL_CLASSES").is_none_or(|v| v != "0"))
}

impl<B: Clone> Pool<B> {
    #[cfg_attr(not(test), allow(dead_code))]
    const fn new(most: usize) -> Pool<B> {
        Self::with_rest(most, REST)
    }

    /// The texture pool: pieces kept to blocks of their size class.
    const fn textures(most: usize) -> Pool<B> {
        let mut pool = Self::with_rest(most, REST);
        pool.classes = true;
        pool
    }

    const fn with_rest(most: usize, rest: u64) -> Pool<B> {
        Pool {
            blocks: Vec::new(),
            resting: VecDeque::new(),
            unavailable: 0,
            spare: 0,
            most,
            retry_growth_at: 0,
            rest,
            grew: 0,
            grew_with_room: 0,
            grew_ahead: 0,
            classes: false,
            mixed: 0,
            use_draining: false,
            drain_picked: 0,
            drain_emptied: 0,
            drain_stuck: 0,
            drain_fallback: 0,
        }
    }

    /// A piece of `len` bytes from a ripe block (or, with `unripe`, from the
    /// one made longest ago) that is empty or, with `class`, of that class.
    fn cut(&mut self, len: u64, align: u64, ripe: Ripe, class: Option<u8>, unripe: bool) -> Option<(usize, u64)> {
        let use_draining = self.use_draining;
        let fits =
            |b: &Block<B>| (use_draining || !b.draining) && class.is_none_or(|c| b.class == c || b.free.whole(BLOCK));
        if unripe {
            // The one that has been there the longest.
            let mut order: Vec<(u64, usize)> = self
                .blocks
                .iter()
                .enumerate()
                .filter_map(|(i, b)| {
                    let b = b.as_ref()?;
                    fits(b).then_some((b.made, i))
                })
                .collect();
            order.sort_unstable();
            return order.into_iter().find_map(|(_, i)| {
                let block = self.blocks[i].as_mut()?;
                let start = block.free.take_best_fit(len, align)?;
                block.free_bytes -= len;
                Some((i, start))
            });
        }
        // Best-fit block packing (from commit 6430d57): prefer higher-occupancy
        // non-empty ripe blocks (smallest `free_bytes < BLOCK`) first so
        // low-occupancy tail blocks drain to empty and return 64 MiB heaps to
        // WDDM; fall back to an empty ripe block only if no non-empty block fits.
        let mut candidates: Vec<(bool, u64, usize)> = self
            .blocks
            .iter()
            .enumerate()
            .filter_map(|(i, b)| {
                let b = b.as_ref()?;
                (ripe.is(b) && b.free_bytes >= len && fits(b)).then_some((b.free.whole(BLOCK), b.free_bytes, i))
            })
            .collect();
        candidates.sort_unstable();
        for (_, _, i) in candidates {
            if let Some(block) = self.blocks[i].as_mut()
                && let Some(start) = block.free.take_best_fit(len, align)
            {
                block.free_bytes -= len;
                return Some((i, start));
            }
        }
        None
    }

    /// A piece of `len` bytes and the memory it lies in, and whether that
    /// part was ever used before; `make` makes a block when none has room.
    fn take(&mut self, len: u64, align: u64, now: u64, make: impl FnMut() -> Option<B>) -> Option<(Piece, B, bool)> {
        self.take_ripe(len, align, now, Ripe::ALL, make)
    }

    /// The same from a block that is ripe, if one has room; `make` makes one
    /// ahead too, when few are empty.
    fn take_ripe(
        &mut self,
        len: u64,
        align: u64,
        now: u64,
        ripe: Ripe,
        mut make: impl FnMut() -> Option<B>,
    ) -> Option<(Piece, B, bool)> {
        // With blocks made ahead, what would be an allocation of its own (and
        // new when the card first reads it) lies in one of those too.
        if len == 0 || len > if ripe.ahead > 0 { BLOCK } else { BLOCK / 2 } {
            return None;
        }
        self.rested(now);
        let class = class_of(len);
        let own = (self.classes && classes_on()).then_some(class);
        let mut found = self.cut(len, align, ripe, own, false);
        if found.is_none() && ripe.ahead > 0 {
            found = self.cut(len, align, ripe, own, true);
        }
        let (i, start) = match found {
            Some(found) => found,
            None => {
                let room: u64 = self.blocks.iter().flatten().map(|b| b.free_bytes).sum();
                match self.grow(now, &mut make) {
                    Some(memory) => {
                        self.grew += 1;
                        if room >= len {
                            self.grew_with_room += 1;
                        }
                        let i = self.add(memory, ripe.started);
                        let block = self.blocks[i].as_mut()?;
                        block.born = now;
                        let start = block.free.take_best_fit(len, align)?;
                        block.free_bytes -= len;
                        (i, start)
                    }
                    None => {
                        // No new block: any block with room, whatever its
                        // class, rather than a texture turned down.
                        let mut any = None;
                        if own.is_some() {
                            any = self
                                .cut(len, align, ripe, None, false)
                                .or_else(|| if ripe.ahead > 0 { self.cut(len, align, ripe, None, true) } else { None });
                            if any.is_some() {
                                self.mixed += 1;
                            }
                        }
                        // Last, one being emptied.
                        if any.is_none() && self.blocks.iter().flatten().any(|b| b.draining) {
                            self.use_draining = true;
                            any = self
                                .cut(len, align, ripe, None, false)
                                .or_else(|| if ripe.ahead > 0 { self.cut(len, align, ripe, None, true) } else { None });
                            self.use_draining = false;
                            if any.is_some() {
                                self.drain_fallback += 1;
                            }
                        }
                        any?
                    }
                }
            }
        };
        if let Some(block) = self.blocks[i].as_mut()
            && (block.used_to == 0 || block.free_bytes + len == BLOCK)
        {
            block.class = class;
        }
        self.unavailable += len;
        if ripe.ahead > 0 {
            if !ripe.is(self.blocks[i].as_ref()?) {
                let n = UNRIPE.fetch_add(1, Ordering::Relaxed) + 1;
                if n.is_power_of_two() {
                    tracing::info!("textures cut from blocks made while lists ran that still run: {n}");
                }
            }
            let empty = self.blocks.iter().flatten().filter(|b| b.free.whole(BLOCK)).count();
            if empty < ripe.ahead
                && let Some(memory) = self.grow(now, &mut make)
            {
                self.grew_ahead += 1;
                let made = self.add(memory, ripe.started);
                if let Some(block) = self.blocks[made].as_mut() {
                    block.born = now;
                }
            }
        }
        let block = self.blocks[i].as_mut()?;
        let again = start < block.used_to;
        block.used_to = block.used_to.max(start + len);
        Some((Piece { block: i, start, len }, block.memory.clone(), again))
    }

    /// A new block from `make`, unless one was refused less than 500 ms ago
    /// (codec-d/cool_fox 08e4574d: a refused 64 MiB block is not asked for
    /// again for each small texture; the blocks there are still used).
    fn grow(&mut self, now: u64, make: &mut impl FnMut() -> Option<B>) -> Option<B> {
        if now < self.retry_growth_at {
            return None;
        }
        let block = make();
        if block.is_none() {
            self.retry_growth_at = now.saturating_add(500);
        }
        block
    }

    fn add(&mut self, memory: B, made: u64) -> usize {
        let i = match self.blocks.iter().position(Option::is_none) {
            Some(i) => i,
            None => {
                self.blocks.push(None);
                self.blocks.len() - 1
            }
        };
        self.blocks[i] = Some(Block {
            memory,
            free: Ranges::new(BLOCK),
            free_bytes: BLOCK,
            used_to: 0,
            made,
            class: 0,
            since: crate::host::now_ms(),
            born: 0,
            draining: false,
            drain_seen: 0,
            drain_moved_at: 0,
            drain_skip_until: 0,
            textures: Vec::new(),
        });
        i
    }

    /// `texture` (a host texture's pointer) was placed in `block`.
    fn note_texture(&mut self, block: usize, texture: usize) {
        if let Some(b) = self.blocks.get_mut(block).and_then(Option::as_mut) {
            b.textures.push(texture);
        }
    }

    /// `piece`, of the host texture `texture`, is back.
    fn give_texture(&mut self, piece: Piece, texture: usize, now: u64) {
        if let Some(b) = self.blocks.get_mut(piece.block).and_then(Option::as_mut)
            && let Some(i) = b.textures.iter().rposition(|&t| t == texture)
        {
            b.textures.swap_remove(i);
        }
        self.give(piece, now);
    }

    /// Room for windows ([`window`]): the free bytes of the blocks in use,
    /// less `reserve`, which stays for the textures to come.
    fn hole_room(&self, reserve: u64) -> u64 {
        let room: u64 = self.blocks.iter().flatten().filter(|b| !b.draining && !b.free.whole(BLOCK)).map(|b| b.free_bytes).sum();
        room.saturating_sub(reserve)
    }

    /// A piece of `len` bytes for a window ([`window`]) in a hole of a block
    /// already in use: never an empty block (those are the textures' to
    /// come, and taking one would make another be made ahead), never a new
    /// one, and only while the blocks in use keep `reserve` free bytes
    /// besides. The emptiest blocks first, where textures, which go to the
    /// fullest first ([`Pool::cut`]), look last.
    fn take_hole(&mut self, len: u64, align: u64, now: u64, ripe: Ripe, reserve: u64) -> Option<(Piece, B)> {
        if len == 0 || len > BLOCK {
            return None;
        }
        self.rested(now);
        if self.hole_room(reserve) < len {
            return None;
        }
        let mut order: Vec<(u64, usize)> = self
            .blocks
            .iter()
            .enumerate()
            .filter_map(|(i, b)| {
                let b = b.as_ref()?;
                (ripe.is(b) && !b.draining && !b.free.whole(BLOCK) && b.free_bytes >= len).then_some((BLOCK - b.free_bytes, i))
            })
            .collect();
        order.sort_unstable();
        for (_, i) in order {
            let Some(block) = self.blocks[i].as_mut() else { continue };
            let Some(start) = block.free.take_best_fit(len, align) else { continue };
            block.free_bytes -= len;
            block.used_to = block.used_to.max(start + len);
            self.unavailable += len;
            return Some((Piece { block: i, start, len }, block.memory.clone()));
        }
        None
    }

    /// Picks the blocks to empty while the card is past its line (`on`):
    /// up to [`DRAIN_MOST`] of those a quarter full or less and a minute old,
    /// the emptiest first. Their textures not used for [`DRAIN_IDLE_MS`] are
    /// let go by the sweep (`crate::resource::let_go_idle`, through
    /// [`draining_textures`]); one that comes back empty goes with the other
    /// empty blocks past the spares ([`Pool::reclaim`]). One of which
    /// nothing went for [`DRAIN_STUCK_MS`] holds textures in use: it is left
    /// for [`DRAIN_SKIP_MS`]. Off again (`on` false), every block takes
    /// pieces as before. Returns how many are being emptied.
    fn drain(&mut self, now: u64, on: bool) -> usize {
        let mut draining = 0;
        let (mut emptied, mut stuck) = (0, 0);
        for block in self.blocks.iter_mut().flatten() {
            if !block.draining {
                continue;
            }
            if block.free.whole(BLOCK) {
                block.draining = false;
                emptied += 1;
            } else if !on {
                block.draining = false;
            } else if block.free_bytes > block.drain_seen {
                block.drain_seen = block.free_bytes;
                block.drain_moved_at = now;
                draining += 1;
            } else if now.saturating_sub(block.drain_moved_at) >= DRAIN_STUCK_MS {
                block.draining = false;
                block.drain_skip_until = now + DRAIN_SKIP_MS;
                stuck += 1;
            } else {
                draining += 1;
            }
        }
        self.drain_emptied += emptied;
        self.drain_stuck += stuck;
        if on && draining < DRAIN_MOST {
            let mut sparse: Vec<(u64, usize)> = self
                .blocks
                .iter()
                .enumerate()
                .filter_map(|(i, b)| {
                    let b = b.as_ref()?;
                    let used = BLOCK - b.free_bytes;
                    (!b.draining
                        && !b.free.whole(BLOCK)
                        && used <= DRAIN_FILL
                        && now >= b.drain_skip_until
                        && now.saturating_sub(b.born) >= DRAIN_YOUNG_MS)
                        .then_some((used, i))
                })
                .collect();
            // Only while the blocks in use hold room enough for what comes.
            let slack: u64 = self.blocks.iter().flatten().filter(|b| !b.free.whole(BLOCK)).map(|b| b.free_bytes).sum();
            if slack >= DRAIN_SLACK {
                sparse.sort_unstable();
                for (_, i) in sparse.into_iter().take(DRAIN_MOST - draining) {
                    if let Some(b) = self.blocks[i].as_mut() {
                        b.draining = true;
                        b.drain_seen = b.free_bytes;
                        b.drain_moved_at = now;
                        draining += 1;
                        self.drain_picked += 1;
                    }
                }
            }
        }
        draining
    }

    fn give(&mut self, piece: Piece, now: u64) {
        self.resting.push_back((now + self.rest, piece));
    }

    /// Makes the pieces that rested long enough free, and lets go of empty
    /// blocks past [`SPARE`].
    fn rested(&mut self, now: u64) {
        self.reclaim(now, SPARES.load(Ordering::Relaxed), false);
    }

    /// [`Pool::rested`] with at most `limit` empty blocks kept; `sweep`: the
    /// empty blocks are looked at even if no piece came back.
    fn reclaim(&mut self, now: u64, limit: usize, sweep: bool) {
        let mut any = false;
        while let Some(&(ready, piece)) = self.resting.front()
            && ready <= now
        {
            self.resting.pop_front();
            if let Some(block) = self.blocks[piece.block].as_mut() {
                block.free.give(piece.start, piece.len);
                block.free_bytes += piece.len;
                self.unavailable -= piece.len;
                any |= block.free.whole(BLOCK);
            }
        }
        // (Without a piece given back too, once there is less room.)
        let most = limit.min(self.most);
        if sweep || any || most < self.spare {
            self.spare = most;
            let mut spare = 0;
            for block in &mut self.blocks {
                if block.as_ref().is_some_and(|b| b.free.whole(BLOCK)) {
                    spare += 1;
                    if spare > most {
                        *block = None;
                    }
                }
            }
        }
    }

    fn blocks(&self) -> usize {
        self.blocks.iter().flatten().count()
    }

    fn reusable_bytes(&mut self, now: u64) -> u64 {
        // Admission can stop new allocations. Expire resting pieces here
        // too, so it can resume without needing a successful take first.
        self.rested(now);
        self.blocks() as u64 * BLOCK - self.unavailable
    }
}

/// A mapped upload buffer's memory.
#[derive(Clone)]
struct Upload(ID3D12Resource, *mut u8);
// SAFETY: the mapping is written by the owners of its pieces, each its own.
unsafe impl Send for Upload {}

static TEXTURES: Mutex<Pool<ID3D12Heap>> = Mutex::new(Pool::textures(SPARE_KEPT));
static STAGING: Mutex<Pool<Upload>> = Mutex::new(Pool::with_rest(STAGING_KEPT, STAGING_REST));

fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Free bytes in existing texture blocks, excluding reservations and pieces
/// still resting after release. Aggregate space, not a guarantee that one
/// contiguous allocation of that size fits.
pub(crate) fn texture_room() -> u64 {
    lock(&TEXTURES).reusable_bytes(now())
}

/// The bytes in use of the block of each of `textures` (host textures'
/// pointers) placed in one; those in none stay `None`
/// ([`crate::residency::yield_order`]).
pub(crate) fn block_use(textures: &mut std::collections::HashMap<usize, Option<u64>>) {
    if textures.is_empty() {
        return;
    }
    let pool = lock(&TEXTURES);
    for block in pool.blocks.iter().flatten() {
        let used = BLOCK - block.free_bytes;
        for texture in &block.textures {
            if let Some(slot) = textures.get_mut(texture) {
                *slot = Some(used);
            }
        }
    }
}

/// For the memory line: blocks of textures and of staging buffers, in MiB.
/// Texture blocks and the bytes their pieces hold (resting ones too), for
/// the card census.
pub(crate) fn texture_fill() -> [u64; 2] {
    let pool = lock(&TEXTURES);
    [pool.blocks() as u64 * BLOCK, pool.unavailable]
}

pub(crate) fn memory() -> [u64; 2] {
    [lock(&TEXTURES).blocks() as u64 * (BLOCK >> 20), lock(&STAGING).blocks() as u64 * (BLOCK >> 20)]
}

/// Pooled textures alive by the size of their piece: up to 64 KiB, 1, 4,
/// 16 and 64 MiB; how many and their bytes (for [`census`]).
static LIVE_COUNT: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
static LIVE_BYTES: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
/// Since the start: textures placed whole in a 64 KiB piece, and the bytes
/// they would have taken at 4 KiB placement (what the host says).
static SMALL_MADE: AtomicU64 = AtomicU64::new(0);
static SMALL_BYTES: AtomicU64 = AtomicU64::new(0);

fn size_class(len: u64) -> usize {
    match len {
        0..=0x1_0000 => 0,
        ..=0x10_0000 => 1,
        ..=0x40_0000 => 2,
        ..=0x100_0000 => 3,
        _ => 4,
    }
}

fn live(len: u64, alive: bool) {
    let c = size_class(len);
    if alive {
        LIVE_COUNT[c].fetch_add(1, Ordering::Relaxed);
        LIVE_BYTES[c].fetch_add(len, Ordering::Relaxed);
    } else {
        LIVE_COUNT[c].fetch_sub(1, Ordering::Relaxed);
        LIVE_BYTES[c].fetch_sub(len, Ordering::Relaxed);
    }
}

/// Every 15 s: how the texture blocks are filled and where their free room
/// lies (`VICTORY_POOL_CENSUS=0`: never). Only counts; nothing changes.
fn census(tick: u64) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    static LAST: AtomicU64 = AtomicU64::new(0);
    if !*ON.get_or_init(|| std::env::var_os("VICTORY_POOL_CENSUS").is_none_or(|v| v != "0")) {
        return;
    }
    let last = LAST.load(Ordering::Relaxed);
    if tick.saturating_sub(last) < 15_000 || LAST.compare_exchange(last, tick, Ordering::Relaxed, Ordering::Relaxed).is_err() {
        return;
    }
    let Ok(pool) = TEXTURES.try_lock() else { return };
    const MIB: u64 = 1 << 20;
    const K64: u64 = 0x1_0000;
    let (mut blocks, mut empty, mut free, mut usable, mut under_1m, mut largest) = (0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
    // Blocks by how full they are: up to a quarter, a half, three quarters, more.
    let mut filled = [0u64; 4];
    let mut free_in = [0u64; 4];
    // Blocks in use by size class ([`class_of`]).
    let mut by_class = [0u64; 3];
    for block in pool.blocks.iter().flatten() {
        blocks += 1;
        if block.free.whole(BLOCK) {
            empty += 1;
            continue;
        }
        by_class[usize::from(block.class.min(2))] += 1;
        let used = BLOCK - block.free_bytes;
        let q = ((used * 4) / BLOCK).min(3) as usize;
        filled[q] += 1;
        free_in[q] += block.free_bytes;
        for (&start, &len) in &block.free.0 {
            free += len;
            largest = largest.max(len);
            if len < MIB {
                under_1m += len;
            }
            let at = start.next_multiple_of(K64);
            usable += (start + len).saturating_sub(at) / K64 * K64;
        }
    }
    let resting: u64 = pool.resting.iter().map(|(_, p)| p.len).sum();
    let (grew, grew_with_room, grew_ahead, mixed) = (pool.grew, pool.grew_with_room, pool.grew_ahead, pool.mixed);
    drop(pool);
    let counts: Vec<u64> = LIVE_COUNT.iter().map(|c| c.load(Ordering::Relaxed)).collect();
    let bytes: Vec<u64> = LIVE_BYTES.iter().map(|b| b.load(Ordering::Relaxed) / MIB).collect();
    let (small_made, small_bytes) = (SMALL_MADE.load(Ordering::Relaxed), SMALL_BYTES.load(Ordering::Relaxed));
    let small_avg = small_bytes.checked_div(small_made).unwrap_or(0);
    tracing::info!(
        blocks,
        empty,
        blocks_by_fill = ?filled,
        free_mb_by_fill = ?free_in.map(|b| b / MIB),
        free_mb = free / MIB,
        usable_64k_mb = usable / MIB,
        under_1mb_mb = under_1m / MIB,
        largest_free_kb = largest >> 10,
        resting_mb = resting / MIB,
        grew,
        grew_with_room,
        grew_ahead,
        mixed,
        blocks_by_class_64k_1m_big = ?by_class,
        live_counts_64k_1m_4m_16m_64m = ?counts,
        live_mb_64k_1m_4m_16m_64m = ?bytes,
        small_64k_avg_kb_at_4k = small_avg >> 10,
        windows_mb = WINDOW_BYTES.load(Ordering::Relaxed) / MIB,
        windows_placed = WINDOWS_PLACED.load(Ordering::Relaxed),
        windows_without_a_hole = WINDOWS_MISSED.load(Ordering::Relaxed),
        "texture pool census"
    );
}

/// Part of a block of mapped upload memory, back in the pool when dropped.
pub(crate) struct StagingPiece(Piece);

impl Drop for StagingPiece {
    fn drop(&mut self) {
        lock(&STAGING).give(self.0, now());
    }
}

/// `bytes` of upload memory, all zeros: the buffer it lies in, where in
/// that buffer, and its mapping. `None`: not pooled.
/// `VICTORY_STAGING_BAR=1`: staging blocks in resizable-BAR card memory (off by default).
fn staging_bar() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_STAGING_BAR").is_some_and(|v| v == "1"))
}

/// Cap for `STAGING` blocks allocated in `NON_LOCAL` (shared PC GPU memory) when
/// Resizable BAR (`GPU_UPLOAD`) is unavailable. On 16 GB RAM PCs (`shared_budget <= 8.5 GiB`),
/// unbounded 64 MiB upload blocks fill the 7.47 GiB WDDM shared segment during world entry
/// and trigger `E_OUTOFMEMORY (0x8007000E)`. Existing blocks in the ring are reused continuously.
fn staging_nonlocal_cap_bytes(shared_budget: u64) -> u64 {
    static OVERRIDE: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    if let Some(bytes) = *OVERRIDE.get_or_init(|| {
        crate::residency::env_override_u64("VICTORY_STAGING_MAX_MB")
            .filter(|&mb| mb > 0)
            .map(|mb| mb << 20)
    }) {
        return bytes;
    }
    const EIGHT_HALF_GIB: u64 = (8 << 30) + (512 << 20);
    if shared_budget > 0 && shared_budget <= EIGHT_HALF_GIB {
        let cap_mb = crate::residency::vram_policy().staging_nonlocal_cap_mb;
        if cap_mb == u64::MAX { 512 << 20 } else { cap_mb << 20 }
    } else {
        u64::MAX
    }
}

/// Number of `STAGING` blocks currently allocated in `NON_LOCAL` (system) memory.
static STAGING_NONLOCAL: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn staging(host: &crate::host::Host, bytes: u64) -> Option<(StagingPiece, ID3D12Resource, u64, *mut u8)> {
    if !on() {
        return None;
    }
    // Copies from a buffer begin at multiples of 512.
    let bytes = bytes.next_multiple_of(512);
    let mut pool = lock(&STAGING);
    let current_blocks = pool.blocks() as u64;
    let (piece, memory, again) = pool.take(bytes, 512, now(), || {
        // (`VICTORY_RESIDENCY=1`: no new block for a texture picked by index
        // while commit is short; those a draw samples now still get one.)
        let speculative = crate::texture::PICKING.get().is_some() && !crate::texture::BAKING.get();
        if speculative && !crate::residency::allow_staging_growth(false) {
            crate::residency::note_staging_deferred();
            return None;
        }
        let vmem = host.video_memory();
        // `VICTORY_STAGING_BAR=1`: the block in the card's memory the CPU maps
        // (resizable BAR) while the card is under 85 % of its budget, so that
        // staging takes none of the PC's memory; else the PC's, as before.
        let on_card = staging_bar()
            && host.mapped_card_memory()
            && vmem.is_none_or(|[budget, used, ..]| {
                used + BLOCK <= budget / 100 * crate::residency::vram_policy().pool_reclaim_percent
            });
        if let Some((buffer, data)) = on_card.then(|| host.mapped_card_buffer(BLOCK, false)).flatten() {
            crate::host::name(&buffer, || "staging of textures (a BAR block)".into());
            return Some(Upload(buffer, data));
        }
        // Falling back to NON_LOCAL (system GPU memory): enforce ring cap and
        // shared-segment headroom for speculative bindless textures so we never
        // exhaust WDDM's 50%-of-RAM shared GPU segment.
        if speculative && let Some([_, _, s_budget, s_used]) = vmem {
            let cap = staging_nonlocal_cap_bytes(s_budget);
            let at_ring_cap = (current_blocks + 1) * BLOCK > cap;
            let over_shared = s_budget > 0 && u128::from(s_used + BLOCK) * 100 >= u128::from(s_budget) * 72;
            if at_ring_cap || over_shared {
                crate::residency::note_staging_deferred();
                return None;
            }
        }
        let (buffer, data) = host.upload_buffer(BLOCK)?;
        STAGING_NONLOCAL.fetch_add(1, Ordering::Relaxed);
        crate::host::name(&buffer, || "staging of textures (a block)".into());
        Some(Upload(buffer, data))
    })?;
    drop(pool);
    let owned = StagingPiece(piece);
    // SAFETY: the piece lies in the block's mapping.
    let data = unsafe { memory.1.add(piece.start as usize) };
    if again {
        // What is not detiled into it (an unmapped texture) uploads zeros,
        // as from a buffer of its own.
        // SAFETY: the piece is ours alone.
        unsafe { std::ptr::write_bytes(data, 0, bytes as usize) };
    }
    Some((owned, memory.0, piece.start, data))
}

/// An object the host texture holds and releases when it goes: its piece
/// is free then.
#[repr(C)]
struct Reclaim {
    methods: &'static [*const (); 3],
    references: AtomicU32,
    piece: Piece,
    /// The host texture's pointer ([`Pool::note_texture`]).
    texture: usize,
    /// A window's buffer ([`window`]), not a texture.
    window: bool,
}

struct Methods([*const (); 3]);
// SAFETY: function addresses only.
unsafe impl Sync for Methods {}

static RECLAIM: Methods = Methods([query as *const (), add_ref as *const (), release as *const ()]);

unsafe extern "system" fn query(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
    const E_NOINTERFACE: HRESULT = HRESULT(0x8000_4002_u32 as i32);
    // SAFETY: COM's arguments.
    unsafe {
        if out.is_null() {
            return HRESULT(0x8000_4003_u32 as i32);
        }
        if iid.as_ref().is_some_and(|iid| *iid == IUnknown::IID) {
            add_ref(this);
            *out = this;
            return HRESULT(0);
        }
        *out = std::ptr::null_mut();
    }
    E_NOINTERFACE
}

unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
    // SAFETY: one of ours, alive while a reference to it is.
    unsafe { (*this.cast::<Reclaim>()).references.fetch_add(1, Ordering::Relaxed) + 1 }
}

unsafe extern "system" fn release(this: *mut c_void) -> u32 {
    // SAFETY: as above; the last reference frees the box it was made as.
    unsafe {
        let left = (*this.cast::<Reclaim>()).references.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            let gone = Box::from_raw(this.cast::<Reclaim>());
            if gone.window {
                WINDOW_BYTES.fetch_sub(gone.piece.len, Ordering::Relaxed);
            } else {
                live(gone.piece.len, false);
            }
            lock(&TEXTURES).give_texture(gone.piece, gone.texture, now());
        }
        left
    }
}

/// Whether textures of 64 KiB and less are placed at multiples of 4 KiB in
/// their block, where the host allows it (`VICTORY_POOL_SMALL=1`; otherwise
/// at multiples of 64 KiB, as every other texture).
///
/// The two device losses of the night of 2026-11-25 with the pool in the
/// report (runs steps-ab2 and start-3) faulted in the same kind of texture:
/// 256x256, block-compressed, 7 levels, placed at a 4 KiB multiple that is no
/// 64 KiB one (offsets 0x406000 and 0x3fe6000 of their blocks), never used
/// before, read by the card the moment its slot was made; the descriptor's
/// base of both lies 0xa000 into the piece, on a 64 KiB multiple, and its
/// first level of 32 KiB from there ends 0x2000 past the piece. Why the card
/// faulted there is not proven; textures at 64 KiB multiples have none of
/// that, for some memory (at most 60 KiB a small texture).
fn small_placement() -> bool {
    #[cfg(feature = "diagnostics")]
    if let Some(on) = crate::ab::pick("VICTORY_POOL_SMALL") {
        return on;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_POOL_SMALL").is_some_and(|v| v != "0"))
}

/// Diagnostics: whether the card reads a pooled texture inside the piece it
/// was placed in. A block's address is taken as the lowest of its textures'
/// descriptor bases less their pieces' starts (a texture's first level may
/// lie past its piece's start, never before it); a texture whose first level
/// the card would read from past its piece's end is said loudly.
#[cfg(feature = "diagnostics")]
fn where_the_card_reads(heap: &ID3D12Heap, texture: &ID3D12Resource, piece: Piece) {
    static BLOCKS: Mutex<Vec<(usize, u64)>> = Mutex::new(Vec::new());
    static SAID: AtomicU64 = AtomicU64::new(0);
    let Some(base) = crate::book::address(texture) else { return };
    let Some(seen) = base.checked_sub(piece.start) else { return };
    let raw = heap.as_raw() as usize;
    let block = {
        let mut blocks = BLOCKS.lock().unwrap_or_else(|e| e.into_inner());
        match blocks.iter_mut().find(|b| b.0 == raw) {
            Some(b) => {
                b.1 = b.1.min(seen);
                b.1
            }
            None => {
                if blocks.len() >= 4096 {
                    blocks.remove(0);
                }
                blocks.push((raw, seen));
                seen
            }
        }
    };
    let into = base - block - piece.start;
    // SAFETY: a live texture.
    let desc = unsafe { texture.GetDesc() };
    // The first level's bytes, as a copy would have them.
    let mut level = 0u64;
    if let Some(host) = crate::host::made_host() {
        // SAFETY: plain query of a valid description.
        unsafe { host.device.GetCopyableFootprints(&desc, 0, 1, 0, None, None, None, Some(&raw mut level)) };
    }
    if into + level > piece.len {
        let n = SAID.fetch_add(1, Ordering::Relaxed) + 1;
        if n <= 50 || n.is_power_of_two() {
            // (Debug only: it assumes a texture's address is its block's
            // start and its piece's offset, which this driver does not
            // keep: 56 false alarms in run pool-1.)
            tracing::debug!(
                times = n,
                base = format_args!("{base:#x}"),
                piece_start = format_args!("{:#x}", piece.start),
                piece_len = format_args!("{:#x}", piece.len),
                into = format_args!("{into:#x}"),
                first_level_bytes = format_args!("{level:#x}"),
                width = desc.Width,
                height = desc.Height,
                levels = desc.MipLevels,
                format = desc.Format.0,
                "POOL: the card reads a pooled texture's first level past the end of the piece it was placed in"
            );
        }
    }
    // Every placement offset and where the first level lies, a few of them.
    static SHOWN: AtomicU64 = AtomicU64::new(0);
    if into > 0 && SHOWN.fetch_add(1, Ordering::Relaxed) < 40 {
        tracing::info!(
            into = format_args!("{into:#x}"),
            piece_start = format_args!("{:#x}", piece.start),
            piece_len = format_args!("{:#x}", piece.len),
            width = desc.Width,
            height = desc.Height,
            levels = desc.MipLevels,
            format = desc.Format.0,
            alignment = desc.Alignment,
            "pool: a texture's first level lies past its piece's start"
        );
    }
}

/// Textures made in the last second ([`fresh`]), and when.
static RECENT: Mutex<VecDeque<(usize, u64)>> = Mutex::new(VecDeque::new());

/// Whether `texture` was made in a block in the last second.
pub(crate) fn fresh(texture: &ID3D12Resource) -> bool {
    let raw = texture.as_raw() as usize;
    let since = now().saturating_sub(1000);
    RECENT.lock().unwrap_or_else(|e| e.into_inner()).iter().rev().take_while(|r| r.1 >= since).any(|r| r.0 == raw)
}

fn made_now(texture: &ID3D12Resource) {
    let now = now();
    let raw = texture.as_raw() as usize;
    {
        let mut recent = RECENT.lock().unwrap_or_else(|e| e.into_inner());
        while recent.front().is_some_and(|r| r.1 + 1000 < now) {
            recent.pop_front();
        }
        recent.push_back((raw, now));
    }
    let begun = crate::host::submissions().0;
    NEWEST_BEGUN.fetch_max(begun, Ordering::Relaxed);
    let mut unseen = UNSEEN.lock().unwrap_or_else(|e| e.into_inner());
    let finished = crate::host::submissions().1;
    // Those every submission begun before them has left behind are no
    // one's concern any more (and a raw pointer may come again).
    unseen.retain(|_, b| *b > finished);
    unseen.insert(raw, begun);
}

/// Pooled textures made while submissions begun before them may still run:
/// the submissions begun when each was made.
static UNSEEN: std::sync::LazyLock<Mutex<std::collections::HashMap<usize, u64>>> = std::sync::LazyLock::new(Default::default);
/// The newest of those numbers (nothing to look up once it has finished).
static NEWEST_BEGUN: AtomicU64 = AtomicU64::new(0);

/// Whether a texture was made in a block while a submission begun before
/// it may still run ([`begun_before`]).
pub(crate) fn any_unseen() -> bool {
    NEWEST_BEGUN.load(Ordering::Relaxed) > crate::host::submissions().1
}

/// The submissions begun when `texture` was made in a block, if one of
/// those may still be on the card: lists already sent then must not find it
/// in a slot they read by index ([`crate::descriptor::host::show_new_later`]).
/// Every device loss with the pool in the report (runs n08, n11, n15,
/// steps-ab2, start-3 and the user's play-1125-2107) was a page fault at the
/// first byte of a texture made that very millisecond, its title slot
/// changed "at once" while lists sent before it read that slot by index.
pub(crate) fn begun_before(texture: &ID3D12Resource) -> Option<u64> {
    if !any_unseen() {
        return None;
    }
    let finished = crate::host::submissions().1;
    let raw = texture.as_raw() as usize;
    let unseen = UNSEEN.lock().unwrap_or_else(|e| e.into_inner());
    unseen.get(&raw).copied().filter(|&begun| begun > finished)
}

/// Makes `texture` give `piece` back when the last reference to it goes.
fn give_back_with(texture: &ID3D12Resource, piece: Piece, window: bool) {
    const KEY: GUID = GUID::from_u128(0x6f0e2f0c_5a59_4b1e_9a3f_7f4d2c9be713);
    let made = Box::into_raw(Box::new(Reclaim {
        methods: &RECLAIM.0,
        references: AtomicU32::new(1),
        piece,
        texture: texture.as_raw() as usize,
        window,
    }));
    // SAFETY: a COM object of ours with one reference, which this takes and
    // drops at the end; the texture takes its own.
    unsafe {
        let object = IUnknown::from_raw(made.cast());
        if texture.SetPrivateDataInterface(&KEY, &object).is_err() {
            // Never given back: the piece stays taken, nothing is reused
            // under a texture that may be alive.
            std::mem::forget(object);
        }
    }
}

/// `VICTORY_POOL_WINDOWS`: windows of title memory go into the holes of the
/// texture blocks when the card has no other room for them (`0`: never, and
/// the blocks hold textures only, as before).
///
/// On 2026-12-03 (session `172523`) the card stood at 95 % of its budget, past
/// the windows' lines, and 4.5-4.7 GB of windows lay in the PC's memory,
/// while the texture blocks held 1.9-2.8 GB free, 25 of them a quarter full
/// or less (1.4 GB free, holes of up to 58 MB). Emptying those blocks failed
/// (`drain_on`): their textures are named by slots. That room is the card's
/// already, counted in its use: a window in it costs the card nothing more.
/// A window there is one directly on the card (`CardCpu::Direct`) in all but
/// where its buffer lies: placed in a block instead of a buffer of its own.
///
/// It needs blocks that take buffers too, which cards of resource heap tier
/// 2 have; on tier 1 the blocks stay textures only and no window goes there.
///
/// Off by default (`VICTORY_POOL_WINDOWS=1`: on): in its one play (session
/// `180554`, 2026-12-03, 6 min) windows took 2.2 GB of holes, the textures
/// that would have filled them went to new blocks (100 -> 113, 7.2 GB), the
/// card went past its budget (14.4 of 14.1 GB) and 4.1 GB of windows still
/// lay in the PC's memory: the same as emptying blocks (`drain_on`). The
/// reserve counted holes under 1 MB (~1 GB of them) that no big texture
/// takes. 23,000 windows found no hole of their size.
fn windows_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_POOL_WINDOWS").is_some_and(|v| v == "1"))
}

/// Free bytes kept in the blocks in use for the textures to come: windows
/// take only what lies past this.
const WINDOW_RESERVE: u64 = 768 << 20;

/// The most bytes of windows in the blocks (`VICTORY_POOL_WINDOWS_MB`).
fn windows_most() -> u64 {
    static MOST: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *MOST.get_or_init(|| crate::residency::env_override_u64("VICTORY_POOL_WINDOWS_MB").unwrap_or(3072) << 20)
}

/// Whether the blocks are made to take buffers too ([`windows_on`]): set
/// with the first block, the same for every block after it.
static MIXED: AtomicBool = AtomicBool::new(false);

/// The flags of a new block of textures.
fn block_flags(device: &ID3D12Device) -> D3D12_HEAP_FLAGS {
    static FLAGS: std::sync::OnceLock<D3D12_HEAP_FLAGS> = std::sync::OnceLock::new();
    *FLAGS.get_or_init(|| {
        let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS::default();
        // SAFETY: a plain query that fills our structure.
        let asked = unsafe {
            device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS, (&raw mut options).cast(), size_of_val(&options) as u32)
        };
        let tier2 = asked.is_ok() && options.ResourceHeapTier.0 >= D3D12_RESOURCE_HEAP_TIER_2.0;
        let mixed = windows_on() && tier2;
        MIXED.store(mixed, Ordering::Relaxed);
        tracing::info!(
            heap_tier = options.ResourceHeapTier.0,
            windows_in_blocks = mixed,
            "texture blocks take {}",
            if mixed { "buffers too (windows go into their holes)" } else { "textures only" }
        );
        if mixed { D3D12_HEAP_FLAG_ALLOW_ALL_BUFFERS_AND_TEXTURES } else { D3D12_HEAP_FLAG_ALLOW_ONLY_NON_RT_DS_TEXTURES }
    })
}

/// Bytes of windows' buffers alive in the blocks (their pieces).
static WINDOW_BYTES: AtomicU64 = AtomicU64::new(0);
/// Since the start: windows placed in a block, and those that found no hole.
static WINDOWS_PLACED: AtomicU64 = AtomicU64::new(0);
static WINDOWS_MISSED: AtomicU64 = AtomicU64::new(0);

/// Bytes windows may still take in the blocks now ([`window`]), all holes
/// together, and the largest hole (one window needs one hole of its size).
pub(crate) fn window_room() -> [u64; 2] {
    if !on() || !MIXED.load(Ordering::Relaxed) {
        return [0, 0];
    }
    let left = windows_most().saturating_sub(WINDOW_BYTES.load(Ordering::Relaxed));
    let Ok(pool) = TEXTURES.try_lock() else { return [0, 0] };
    let room = pool.hole_room(WINDOW_RESERVE).min(left);
    let largest = pool
        .blocks
        .iter()
        .flatten()
        .filter(|b| !b.draining && !b.free.whole(BLOCK))
        .flat_map(|b| b.free.0.values().copied())
        .max()
        .unwrap_or(0);
    [room, largest.min(room)]
}

/// A buffer of `size` bytes (unordered access, as a window directly on the
/// card) in a hole of a texture block ([`windows_on`]); `None`: no blocks
/// that take buffers, no hole of the size, or too little room left for the
/// textures. Its piece comes back when the buffer goes, as a texture's.
pub(crate) fn window(device: &ID3D12Device, size: u64) -> Option<ID3D12Resource> {
    if !on() || !MIXED.load(Ordering::Relaxed) {
        return None;
    }
    let d = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: size.max(1),
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    // SAFETY: a plain query of a valid description.
    let info = unsafe { device.GetResourceAllocationInfo(0, &[d]) };
    if info.SizeInBytes == u64::MAX {
        return None;
    }
    let len = info.SizeInBytes;
    if WINDOW_BYTES.fetch_add(len, Ordering::Relaxed) + len > windows_most() {
        WINDOW_BYTES.fetch_sub(len, Ordering::Relaxed);
        return None;
    }
    let taken = lock(&TEXTURES).take_hole(len, info.Alignment.max(1), now(), Ripe::now(), WINDOW_RESERVE);
    let Some((piece, heap)) = taken else {
        WINDOW_BYTES.fetch_sub(len, Ordering::Relaxed);
        WINDOWS_MISSED.fetch_add(1, Ordering::Relaxed);
        return None;
    };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: the piece is no one else's; the heap lives while a piece of it
    // is taken.
    let result = unsafe { device.CreatePlacedResource(&heap, piece.start, &d, D3D12_RESOURCE_STATE_COMMON, None, &mut made) };
    match (result, made) {
        (Ok(()), Some(made)) => {
            give_back_with(&made, piece, true);
            WINDOWS_PLACED.fetch_add(1, Ordering::Relaxed);
            #[cfg(feature = "diagnostics")]
            crate::book::made(&made, || "a window in a block of textures".into());
            Some(made)
        }
        (result, _) => {
            if let Err(e) = result {
                tracing::warn!(error = %e, size, "no window in a block of textures");
            }
            lock(&TEXTURES).give(piece, now());
            WINDOW_BYTES.fetch_sub(len, Ordering::Relaxed);
            None
        }
    }
}

/// A texture of `desc` (no target, depth or unordered access) in a block;
/// `None`: not pooled, or the host refused.
///
/// # Safety
/// `desc` is a valid description.
pub(crate) unsafe fn texture(
    device: &ID3D12Device,
    desc: *const D3D12_RESOURCE_DESC,
    state: D3D12_RESOURCE_STATES,
) -> Option<ID3D12Resource> {
    if !on() {
        return None;
    }
    // Small textures lie at multiples of 4 KiB where the host allows it
    // (the top mip is 64 KiB at most) and [`small_placement`] says so: 64 KiB
    // each otherwise.
    // SAFETY: the caller's description.
    let mut d = unsafe { *desc };
    d.Alignment = if small_placement() { u64::from(D3D12_SMALL_RESOURCE_PLACEMENT_ALIGNMENT) } else { 0 };
    // SAFETY: plain queries.
    let mut info = unsafe { device.GetResourceAllocationInfo(0, &[d]) };
    if info.SizeInBytes == u64::MAX || info.Alignment != d.Alignment {
        d.Alignment = 0;
        info = unsafe { device.GetResourceAllocationInfo(0, &[d]) };
    }
    if info.SizeInBytes == u64::MAX {
        return None;
    }
    #[cfg_attr(not(feature = "diagnostics"), allow(unused_variables))]
    let (piece, heap, again) = lock(&TEXTURES).take_ripe(info.SizeInBytes, info.Alignment.max(1), now(), Ripe::now(), || {
        let desc = D3D12_HEAP_DESC {
            SizeInBytes: BLOCK,
            Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
            Alignment: 0,
            Flags: block_flags(device) | crate::host::not_resident(),
        };
        let mut heap: Option<ID3D12Heap> = None;
        // SAFETY: plain creation.
        if let Err(e) = unsafe { device.CreateHeap(&desc, &mut heap) } {
            crate::residency::allocation_error(&e);
            tracing::warn!(error = %e, "no block of texture memory");
        }
        if let Some(h) = &heap
            && let Err(e) = crate::host::resident(device, h).and_then(|()| crate::host::mapped(device))
        {
            tracing::warn!(error = %e, "a block of texture memory is not resident");
            return None;
        }
        heap
    })?;
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: the piece is no one else's; the heap lives while a piece of
    // it is taken.
    let result = unsafe { device.CreatePlacedResource(&heap, piece.start, &d, state, None, &mut made) };
    match (result, made) {
        (Ok(()), Some(made)) => {
            live(piece.len, true);
            if piece.len == 0x1_0000 && d.Alignment == 0 {
                // What the same texture would take at 4 KiB placement (counted only).
                let mut small = d;
                small.Alignment = u64::from(D3D12_SMALL_RESOURCE_PLACEMENT_ALIGNMENT);
                // SAFETY: a plain query of a valid description.
                let at_4k = unsafe { device.GetResourceAllocationInfo(0, &[small]) };
                if at_4k.SizeInBytes != u64::MAX && at_4k.Alignment == small.Alignment {
                    SMALL_MADE.fetch_add(1, Ordering::Relaxed);
                    SMALL_BYTES.fetch_add(at_4k.SizeInBytes, Ordering::Relaxed);
                }
            }
            give_back_with(&made, piece, false);
            lock(&TEXTURES).note_texture(piece.block, made.as_raw() as usize);
            made_now(&made);
            #[cfg(feature = "diagnostics")]
            {
                crate::book::made(&made, || "a texture in a block".into());
                where_the_card_reads(&heap, &made, piece);
                crate::book::block(&heap, &made, piece.start, BLOCK);
                crate::book::note(made.as_raw() as usize, || {
                    let block = lock(&TEXTURES).blocks.get(piece.block).and_then(Option::as_ref).map(|b| (b.made, b.since));
                    let (submission, since) = block.unwrap_or_default();
                    format!(
                        "; piece {:#x}+{:#x} of block {} {:#x} made {:.1} s before it at submission {submission}, used before: {again}, made at submissions {:?}",
                        piece.start,
                        piece.len,
                        piece.block,
                        heap.as_raw() as usize,
                        now().saturating_sub(since) as f64 / 1e3,
                        crate::host::submissions()
                    )
                });
            }
            Some(made)
        }
        _ => {
            lock(&TEXTURES).give(piece, now());
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reusable_bytes_exclude_reserved_and_resting_pieces() {
        let mut pool = Pool::new(SPARE);
        let (piece, _, _) = pool.take(BLOCK / 2, 1, 0, || Some(1)).unwrap();
        // A piece is reserved before CreatePlacedResource can succeed.
        assert_eq!(pool.reusable_bytes(0), BLOCK / 2);
        pool.give(piece, 0);
        assert_eq!(pool.reusable_bytes(REST - 1), BLOCK / 2);
        // A budget query alone makes the rested piece available again.
        assert_eq!(pool.reusable_bytes(REST), BLOCK);
        pool.reclaim(REST, 0, true);
        assert_eq!(pool.reusable_bytes(REST), 0);
    }

    #[test]
    fn reusable_bytes_track_alignment_and_block_slot_reuse() {
        let mut pool = Pool::new(SPARE);
        let (first, _, _) = pool.take(100, 64, 0, || Some(1)).unwrap();
        let (second, _, _) = pool.take(100, 64, 0, || Some(1)).unwrap();
        assert_eq!((first.start, second.start), (0, 128));
        assert_eq!(pool.reusable_bytes(0), BLOCK - 200);
        // Alignment padding remains available to smaller allocations.
        let (padding, _, _) = pool.take(28, 4, 0, || None).unwrap();
        assert_eq!(padding.start, 100);
        assert_eq!(pool.reusable_bytes(0), BLOCK - 228);
        for piece in [first, second, padding] {
            pool.give(piece, 0);
        }
        pool.reclaim(REST, 0, true);
        assert_eq!(pool.reusable_bytes(REST), 0);
        let (next, _, _) = pool.take(512, 512, REST, || Some(2)).unwrap();
        assert_eq!(next.block, first.block);
        assert_eq!(pool.reusable_bytes(REST), BLOCK - 512);
    }

    #[test]
    fn windows_go_into_holes_of_blocks_in_use_past_the_reserve_and_never_grow_the_pool() {
        const MIB: u64 = 1 << 20;
        let mut pool: Pool<u32> = Pool::textures(SPARE);
        let (big, _, _) = pool.take(24 * MIB, 65536, 0, || Some(1)).unwrap();
        let (small, _, _) = pool.take(16 << 10, 4096, 0, || Some(2)).unwrap();
        assert_ne!(big.block, small.block);
        let before = pool.reusable_bytes(0);
        // Not past the reserve the textures keep.
        assert!(pool.take_hole(8 * MIB, 65536, 0, Ripe::ALL, 100 * MIB).is_none());
        // The emptiest block in use first.
        let (window, memory) = pool.take_hole(8 * MIB, 65536, 0, Ripe::ALL, 0).unwrap();
        assert_eq!((window.block, memory), (small.block, 2));
        assert_eq!(pool.reusable_bytes(0), before - 8 * MIB);
        // No hole of the size: none, and no block made for it.
        let blocks = pool.blocks();
        assert!(pool.take_hole(60 * MIB, 65536, 0, Ripe::ALL, 0).is_none());
        assert_eq!(pool.blocks(), blocks);
        // An empty block is the textures' to come, never a window's.
        pool.give(big, 0);
        pool.reclaim(REST, SPARE, true);
        assert!(pool.blocks[big.block].as_ref().is_some_and(|b| b.free.whole(BLOCK)));
        let (next, _) = pool.take_hole(4 * MIB, 65536, REST, Ripe::ALL, 0).unwrap();
        assert_eq!(next.block, small.block);
        assert!(pool.take_hole(56 * MIB, 65536, REST, Ripe::ALL, 0).is_none());
        // Its piece comes back as a texture's does.
        pool.give(window, REST);
        pool.reclaim(2 * REST, SPARE, true);
        let (again, _) = pool.take_hole(8 * MIB, 65536, 2 * REST, Ripe::ALL, 0).unwrap();
        assert_eq!(again.block, small.block);
    }

    #[test]
    fn size_classes_keep_to_blocks_of_their_own_and_mix_only_without_a_new_block() {
        const MIB: u64 = 1 << 20;
        let mut pool: Pool<u32> = Pool::textures(SPARE);
        let (big, _, _) = pool.take(4 * MIB, 65536, 0, || Some(1)).unwrap();
        // A small one goes to a block of its own, not into the big one's.
        let (small, memory, _) = pool.take(16 << 10, 4096, 0, || Some(2)).unwrap();
        assert_ne!(small.block, big.block);
        assert_eq!(memory, 2);
        // Another of each class goes with its own.
        let (small2, _, _) = pool.take(32 << 10, 4096, 0, || None).unwrap();
        assert_eq!(small2.block, small.block);
        let (mid, _, _) = pool.take(MIB, 65536, 0, || Some(3)).unwrap();
        assert!(mid.block != big.block && mid.block != small.block);
        let (big2, _, _) = pool.take(8 * MIB, 65536, 0, || None).unwrap();
        assert_eq!(big2.block, big.block);
        // No new block to be had: into any block with room, not turned down.
        let mut full: Pool<u32> = Pool::textures(SPARE);
        let (b, _, _) = full.take(4 * MIB, 65536, 0, || Some(1)).unwrap();
        let (s, _, _) = full.take(16 << 10, 4096, 0, || None).unwrap();
        assert_eq!(s.block, b.block);
        assert_eq!(full.mixed, 1);
        // Once its pieces are back, a block takes any class again.
        for piece in [big, big2] {
            pool.give(piece, 0);
        }
        pool.reclaim(REST, SPARE_KEPT, true);
        let (small3, _, _) = pool.take(16 << 10, 4096, REST, || None).unwrap();
        assert_eq!(small3.block, small.block);
        let (mid2, _, _) = pool.take(2 * MIB, 65536, REST, || None).unwrap();
        assert_eq!(mid2.block, big.block);
    }

    #[test]
    fn sparse_blocks_are_emptied_and_cut_from_only_for_want_of_room() {
        const MIB: u64 = 1 << 20;
        let mut pool: Pool<u32> = Pool::textures(SPARE_KEPT);
        // Ten blocks of 8 MiB pieces, one piece left in each: 560 MiB of room.
        let mut kept = Vec::new();
        for k in 0..10u32 {
            for j in 0..8 {
                let (piece, _, _) = pool.take(8 * MIB, 65536, 0, || Some(k)).unwrap();
                assert_eq!(piece.block, k as usize);
                if j == 0 {
                    kept.push(piece);
                } else {
                    pool.give(piece, 0);
                }
            }
        }
        pool.reclaim(REST, SPARE_KEPT, true);
        // Not in their first minute.
        assert_eq!(pool.drain(REST, true), 0);
        let now = DRAIN_YOUNG_MS + REST;
        assert_eq!(pool.drain(now, true), DRAIN_MOST);
        let draining = |pool: &Pool<u32>| (0..10).filter(|&i| pool.blocks[i].as_ref().unwrap().draining).collect::<Vec<_>>();
        assert_eq!(draining(&pool), (0..8).collect::<Vec<_>>());
        // Off: every block takes pieces again; on: the same ones again.
        assert_eq!(pool.drain(now, false), 0);
        assert!(draining(&pool).is_empty());
        assert_eq!(pool.drain(now, true), DRAIN_MOST);
        // New pieces go to the others while they have room...
        for _ in 0..14 {
            let (piece, _, _) = pool.take(8 * MIB, 65536, now, || None).unwrap();
            assert!(piece.block >= 8, "block {}", piece.block);
        }
        // ... and to one being emptied rather than nowhere.
        let (last, _, _) = pool.take(8 * MIB, 65536, now, || None).unwrap();
        assert!(last.block < 8);
        assert_eq!(pool.drain_fallback, 1);
        // One that comes back empty is no longer being emptied.
        let first = kept.iter().copied().find(|p| p.block == last.block).unwrap();
        pool.give(first, now);
        pool.give(last, now);
        pool.reclaim(now + REST, SPARE_KEPT, true);
        assert_eq!(pool.drain(now + REST, true), DRAIN_MOST - 1);
        assert_eq!(pool.drain_emptied, 1);
        assert!(pool.blocks[last.block].as_ref().unwrap().free.whole(BLOCK));
        // Those of which nothing went for a while are left, and not picked again soon.
        assert_eq!(pool.drain(now + DRAIN_STUCK_MS, true), 0);
        assert_eq!(pool.drain_stuck, DRAIN_MOST as u64 - 1);
        assert!(draining(&pool).is_empty());
        // Pieces given back are dropped from the block's textures.
        let mut tracked: Pool<u32> = Pool::textures(SPARE);
        let (piece, _, _) = tracked.take(MIB, 65536, 0, || Some(1)).unwrap();
        tracked.note_texture(piece.block, 0x1000);
        tracked.note_texture(piece.block, 0x2000);
        tracked.give_texture(piece, 0x1000, 0);
        assert_eq!(tracked.blocks[piece.block].as_ref().unwrap().textures, vec![0x2000]);
    }

    #[test]
    fn reusable_bytes_match_free_ranges_through_allocation_and_reclaim() {
        let mut pool = Pool::new(SPARE);
        let mut held = VecDeque::new();
        for tick in 0..400 {
            let now = tick * 100;
            let size = (tick % 7 + 1) * 65536;
            let ripe = Ripe { started: tick, finished: tick.saturating_sub(2), ahead: 2 };
            let (piece, _, _) = pool.take_ripe(size, 65536, now, ripe, || Some(1)).unwrap();
            held.push_back(piece);
            if held.len() > 7 {
                pool.give(held.pop_front().unwrap(), now);
            }
            let reusable = pool.reusable_bytes(now);
            let free: u64 = pool.blocks.iter().flatten().flat_map(|b| b.free.0.values()).sum();
            assert_eq!(reusable, free, "tick {tick}");
        }
        for piece in held {
            pool.give(piece, 40000);
        }
        pool.reclaim(40000 + REST, 0, true);
        assert_eq!(pool.reusable_bytes(40000 + REST), 0);
        assert_eq!(pool.unavailable, 0);
    }

    #[test]
    fn a_failed_block_is_not_retried_for_each_small_upload() {
        let mut pool: Pool<u32> = Pool::new(2);
        let calls = std::cell::Cell::new(0);
        let refuse = || {
            calls.set(calls.get() + 1);
            None
        };
        for size in [704008, 179720, 179720, 24080, 48648, 524288, 89616, 351760] {
            assert!(pool.take(size, 512, 12, refuse).is_none());
        }
        assert_eq!(calls.get(), 1);
        assert!(pool.take(24080, 512, 1012, || Some(1)).is_some());
    }

    #[test]
    fn budget_tick_reclaims_idle_blocks_without_reusing_live_or_resting_pieces() {
        let mut pool = Pool::new(STAGING_KEPT);
        let (held, _, _) = pool.take(BLOCK / 2, 1, 0, || Some(1)).unwrap();
        let (resting, _, _) = pool.take(BLOCK / 2, 1, 0, || Some(2)).unwrap();
        pool.give(resting, 0);
        for i in 0..12 {
            pool.add(i, 0);
        }
        pool.reclaim(0, staging_spares(SPARE_KEPT, false, false), true);
        assert_eq!(pool.blocks(), STAGING_KEPT + 1);
        pool.reclaim(REST - 1, staging_spares(SPARE_KEPT, true, false), true);
        assert_eq!(pool.blocks(), 2);
        assert_eq!(pool.resting.len(), 1);
        pool.reclaim(REST, staging_spares(SPARE_KEPT, true, true), true);
        assert_eq!(pool.blocks(), 1);
        assert!(pool.resting.is_empty());
        pool.give(held, REST);
        pool.reclaim(2 * REST, 0, true);
        assert_eq!(pool.blocks(), 0);
    }

    #[test]
    fn ranges_are_cut_aligned_and_join_again() {
        let mut r = Ranges::new(1024);
        assert_eq!(r.take(100, 64), Some(0));
        assert_eq!(r.take(100, 64), Some(128));
        assert_eq!(r.take(28, 4), Some(100));
        assert_eq!(r.take(2000, 4), None);
        r.give(128, 100);
        r.give(0, 100);
        assert!(!r.whole(1024));
        r.give(100, 28);
        assert!(r.whole(1024));
    }

    #[test]
    fn empty_blocks_stay_while_the_card_has_room() {
        assert_eq!(spares(Some([100, 84, 0, 0]), true), SPARE_KEPT);
        assert_eq!(spares(Some([100, 85, 0, 0]), true), SPARE);
        assert_eq!(spares(Some([100, 10, 0, 0]), false), SPARE);
        assert_eq!(spares(None, true), SPARE);
    }

    #[test]
    fn pieces_never_overlap_and_rest_before_they_are_used_again() {
        let mut pool: Pool<u32> = Pool::new(SPARE);
        let made = std::cell::Cell::new(0);
        let make = || {
            made.set(made.get() + 1);
            Some(made.get())
        };
        let mut taken: Vec<Piece> = Vec::new();
        for i in 0..500u64 {
            let (p, _, again) = pool.take(65536 * (1 + i % 7), 65536, 0, make).unwrap();
            assert!(!again);
            assert!(taken.iter().all(|q| q.block != p.block || p.start + p.len <= q.start || q.start + q.len <= p.start));
            taken.push(p);
        }
        let blocks = pool.blocks();
        assert!(blocks >= 2);
        // Given back at 10: not used again before 10 + REST.
        let first = taken[0];
        pool.give(first, 10);
        let (p, _, _) = pool.take(first.len, 65536, 10 + REST - 1, make).unwrap();
        assert_ne!((p.block, p.start), (first.block, first.start));
        let (q, _, again) = pool.take(first.len, 65536, 10 + REST, make).unwrap();
        assert_eq!((q.block, q.start, again), (first.block, first.start, true));
        // Everything back: the empty blocks past the spare ones go.
        for p in taken.drain(1..).chain([p, q]) {
            pool.give(p, 20);
        }
        pool.rested(20 + REST);
        assert_eq!(pool.blocks(), blocks.min(SPARE));
        // Too big for a block, and a block that cannot be made.
        assert!(pool.take(BLOCK, 65536, 30, make).is_none());
        let mut none: Pool<u32> = Pool::new(SPARE);
        assert!(none.take(65536, 65536, 0, || None).is_none());
    }

    #[test]
    fn pieces_come_from_blocks_older_than_the_lists_that_run() {
        let mut pool: Pool<u64> = Pool::new(SPARE_KEPT);
        let made = std::cell::Cell::new(0);
        let make = || {
            made.set(made.get() + 1);
            Some(made.get())
        };
        let at = |started, finished| Ripe { started, finished, ahead: 2 };
        let take = |pool: &mut Pool<u64>, ripe| pool.take_ripe(BLOCK / 2, 65536, 0, ripe, make).unwrap().1;
        // Nothing runs: at once, and two are made ahead, one a time.
        assert_eq!(take(&mut pool, at(0, 0)), 1);
        assert_eq!(made.get(), 2);
        assert_eq!(take(&mut pool, at(0, 0)), 1);
        assert_eq!(made.get(), 3);
        // 4 is made while submission 5 runs.
        assert_eq!(take(&mut pool, at(5, 4)), 2);
        assert_eq!(made.get(), 4);
        assert_eq!(take(&mut pool, at(5, 4)), 2);
        assert_eq!(take(&mut pool, at(6, 4)), 3);
        assert_eq!(take(&mut pool, at(6, 4)), 3);
        // None is ripe: the oldest; it is ripe once 5 has finished.
        assert_eq!(take(&mut pool, at(7, 4)), 4);
        assert_eq!(take(&mut pool, at(7, 5)), 4);
        // A whole block's worth too.
        assert_eq!(pool.take_ripe(BLOCK, 65536, 0, at(8, 7), make).unwrap().1, 5);
        // Off: the first with room, whatever its age, none ahead.
        let n = made.get();
        assert_eq!(pool.take(BLOCK / 2, 65536, 0, make).unwrap().1, 6);
        assert_eq!(made.get(), n);
        assert!(pool.take(BLOCK, 65536, 0, make).is_none());
    }

    /// Whether a block of the card's memory counts in this process's private
    /// bytes (commit) on this host: `cargo test -p victory-gpu --lib --
    /// --ignored pool::tests::vram_commit --nocapture`.
    #[test]
    #[ignore]
    fn vram_commit() {
        use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let private = || {
            let mut c: PROCESS_MEMORY_COUNTERS_EX = unsafe { std::mem::zeroed() };
            c.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            // SAFETY: a structure of its size.
            unsafe { GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast(), c.cb) };
            c.PrivateUsage as f64 / f64::from(1u32 << 30)
        };
        let Some(host) = crate::host::host() else { return };
        let before = private();
        let mut heaps = Vec::new();
        for kind in [D3D12_HEAP_TYPE_DEFAULT] {
            for _ in 0..32 {
                let desc = D3D12_HEAP_DESC {
                    SizeInBytes: BLOCK,
                    Properties: D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() },
                    Alignment: 0,
                    Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_NON_RT_DS_TEXTURES,
                };
                let mut heap: Option<ID3D12Heap> = None;
                // SAFETY: plain creation.
                unsafe { host.device.CreateHeap(&desc, &mut heap) }.unwrap();
                heaps.push(heap.unwrap());
            }
        }
        let after = private();
        println!("2 GiB of DEFAULT texture heaps: private bytes {before:.2} -> {after:.2} GiB");
    }

    /// Holds `VICTORY_HOG_GB` GiB (default 8) of the card's memory for
    /// `VICTORY_HOG_S` seconds (default 330), so a game started meanwhile sees
    /// the budget of a smaller card: `cargo test -p victory-gpu --lib --
    /// --ignored pool::tests::vram_hog --nocapture`.
    #[test]
    #[ignore]
    fn vram_hog() {
        let Some(host) = crate::host::host() else { return };
        let gb: u64 = std::env::var("VICTORY_HOG_GB").ok().and_then(|v| v.parse().ok()).unwrap_or(8);
        let secs: u64 = std::env::var("VICTORY_HOG_S").ok().and_then(|v| v.parse().ok()).unwrap_or(330);
        let mut heaps = Vec::new();
        for _ in 0..gb * 16 {
            let desc = D3D12_HEAP_DESC {
                SizeInBytes: BLOCK,
                Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                Alignment: 0,
                Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
            };
            let mut heap: Option<ID3D12Heap> = None;
            // SAFETY: plain creation.
            if unsafe { host.device.CreateHeap(&desc, &mut heap) }.is_err() {
                break;
            }
            heaps.push(heap.unwrap());
        }
        println!("holding {} MiB of the card's memory for {secs} s", heaps.len() as u64 * (BLOCK >> 20));
        std::thread::sleep(std::time::Duration::from_secs(secs));
    }

    /// A texture placed in a heap holds no reference to it that its count
    /// shows (this host, 2026-11-25: 1 before placing, 1 with the texture):
    /// the pool must not count on one, and does not (a block goes only with
    /// every piece back and rested, [`Pool::rested`]). Said here, and the
    /// count is the same again once the texture went.
    #[test]
    fn a_placed_texture_holds_its_heap() {
        let Some(host) = crate::host::host() else { return };
        let desc = D3D12_HEAP_DESC {
            SizeInBytes: 1 << 20,
            Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
            Alignment: 0,
            Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_NON_RT_DS_TEXTURES,
        };
        let mut heap: Option<ID3D12Heap> = None;
        // SAFETY: plain creation.
        unsafe { host.device.CreateHeap(&desc, &mut heap) }.unwrap();
        let heap = heap.unwrap();
        let before = crate::host::references(&heap);
        let texture_desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: 256,
            Height: 256,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        let mut made: Option<ID3D12Resource> = None;
        // SAFETY: a live heap, a valid description.
        unsafe { host.device.CreatePlacedResource(&heap, 0, &texture_desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made) }.unwrap();
        let made = made.unwrap();
        let held = crate::host::references(&heap);
        println!("heap references: {before} before placing, {held} with a texture in it");
        assert!(held >= before);
        drop(made);
        assert_eq!(crate::host::references(&heap), before);
    }

    /// A block made with this host's flags ([`block_flags`]) takes a
    /// texture and, where it takes buffers too, a window's buffer beside it.
    #[test]
    fn a_block_takes_a_window_beside_a_texture_where_the_card_allows() {
        let Some(host) = crate::host::host() else { return };
        let flags = block_flags(&host.device);
        let desc = D3D12_HEAP_DESC {
            SizeInBytes: BLOCK,
            Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
            Alignment: 0,
            Flags: flags,
        };
        let mut heap: Option<ID3D12Heap> = None;
        // SAFETY: plain creation.
        unsafe { host.device.CreateHeap(&desc, &mut heap) }.unwrap();
        let heap = heap.unwrap();
        let texture_desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: 256,
            Height: 256,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        let mut texture: Option<ID3D12Resource> = None;
        // SAFETY: a live heap, a valid description.
        unsafe { host.device.CreatePlacedResource(&heap, 0, &texture_desc, D3D12_RESOURCE_STATE_COMMON, None, &mut texture) }.unwrap();
        let buffer_desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: 4 << 20,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let mut buffer: Option<ID3D12Resource> = None;
        // SAFETY: as above, past the texture.
        let placed = unsafe { host.device.CreatePlacedResource(&heap, 4 << 20, &buffer_desc, D3D12_RESOURCE_STATE_COMMON, None, &mut buffer) };
        let mixed = MIXED.load(Ordering::Relaxed);
        println!("block flags {:#x}, windows in blocks {mixed}, buffer placed: {}", flags.0, placed.is_ok());
        assert_eq!(placed.is_ok(), mixed);
        if let Some(buffer) = buffer {
            // SAFETY: a live buffer.
            assert_ne!(unsafe { buffer.GetGPUVirtualAddress() }, 0);
        }
    }

    /// A pooled texture's piece comes back when its last reference goes, not
    /// before; its staging piece begins as zeros.
    #[test]
    fn a_texture_gives_its_piece_back_when_it_goes() {
        let Some(host) = crate::host::host() else { return };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: 256,
            Height: 256,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        // SAFETY: a valid description.
        let Some(t) = (unsafe { texture(&host.device, &desc, D3D12_RESOURCE_STATE_COMMON) }) else { return };
        assert_eq!(crate::host::references(&t), 1, "what the texture holds is no reference to it");
        let resting = || lock(&TEXTURES).resting.len();
        let before = resting();
        let other = t.clone();
        drop(t);
        assert_eq!(resting(), before);
        drop(other);
        assert_eq!(resting(), before + 1);
        // SAFETY: the piece's mapping, 4096 bytes of it ours.
        unsafe {
            let (piece, _, at, data) = staging(host, 4096).unwrap();
            assert!(at.is_multiple_of(512));
            std::ptr::write_bytes(data, 0xAB, 4096);
            drop(piece);
            lock(&STAGING).rested(u64::MAX);
            let (_piece, _, _, data) = staging(host, 4096).unwrap();
            assert!((0..4096).all(|i| *data.add(i) == 0));
            // SAFETY: plain query.
            assert!(host.device.GetDeviceRemovedReason().is_ok());
        }
    }
}
