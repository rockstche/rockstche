//! Copies of buffer objects and taken buffers that the CPU writes in card memory (`crate::shadow`,
//! `ROCKSTCHE_BUFOBJ_MAPPED`), kept for the next copy of the same size once they are let go
//! (`ROCKSTCHE_COPY_KEEP=0` turns it off).
//!
//! Such a copy was only made while the card was under four fifths of its budget. Once the world had
//! filled it, one let go could not be made again, and each new copy, several a frame in a crowd, went
//! up through upload memory and the copy queue, which submissions wait for. A copy kept here gives
//! its place to the next one, and no memory is asked for. For small ones the budget is no longer
//! asked (`crate::shadow`): the copy made in their place takes as much of the card's memory.
//!
//! **When a buffer is free.** The copy lets go of it when nothing of the layer needs the copy, but
//! view slots and lists hold the buffer itself. So one is given out only once the reference held
//! here is the last, which is when the host would have destroyed it.
//!
//! Its first upload writes the whole of what the title sees; the rest of the buffer is zeroed by
//! the taker ([`zero_rest`]), as in a buffer newly made.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
use windows::core::Interface;

/// The most bytes kept, on a card with room for the mapped copies at all (10 GB or more).
const MOST: u64 = 64 << 20;
/// One not taken in this time is let go.
const LASTS: Duration = Duration::from_secs(20);
/// How often buffers still held by others are looked at.
const LOOK: Duration = Duration::from_millis(5);

/// A buffer of `size` bytes with its mapping, `counted` bytes counted for it by `crate::shadow`.
pub(crate) struct Kept<B = ID3D12Resource> {
    pub(crate) buffer: B,
    pub(crate) data: usize,
    pub(crate) size: u64,
    pub(crate) counted: u64,
}

/// The buffers kept: those others may still hold, and those free by their size.
struct Keep<B> {
    held: Vec<(Instant, Kept<B>)>,
    free: BTreeMap<u64, Vec<(Instant, Kept<B>)>>,
    bytes: u64,
}

impl<B> Keep<B> {
    const fn new() -> Self {
        Keep { held: Vec::new(), free: BTreeMap::new(), bytes: 0 }
    }

    /// Keeps `kept`; gives it back where the bound is met.
    fn give(&mut self, now: Instant, kept: Kept<B>) -> Result<(), Kept<B>> {
        if self.bytes + kept.counted > MOST {
            return Err(kept);
        }
        self.bytes += kept.counted;
        self.held.push((now, kept));
        Ok(())
    }

    /// A free buffer of `size` bytes, the one let go last.
    fn take(&mut self, size: u64) -> Option<Kept<B>> {
        let of_size = self.free.get_mut(&size)?;
        let (_, kept) = of_size.pop()?;
        if of_size.is_empty() {
            self.free.remove(&size);
        }
        self.bytes -= kept.counted;
        Some(kept)
    }

    /// Those `alone` says nobody else holds become free; those kept for longer than [`LASTS`] go.
    fn look(&mut self, now: Instant, alone: impl Fn(&B) -> bool) -> Vec<Kept<B>> {
        let mut gone = Vec::new();
        for (since, kept) in std::mem::take(&mut self.held) {
            if now.duration_since(since) >= LASTS {
                gone.push(kept);
            } else if alone(&kept.buffer) {
                self.free.entry(kept.size).or_default().push((since, kept));
            } else {
                self.held.push((since, kept));
            }
        }
        for of_size in self.free.values_mut() {
            let mut i = 0;
            while i < of_size.len() {
                if now.duration_since(of_size[i].0) >= LASTS {
                    gone.push(of_size.remove(i).1);
                } else {
                    i += 1;
                }
            }
        }
        self.free.retain(|_, of_size| !of_size.is_empty());
        self.bytes -= gone.iter().map(|k| k.counted).sum::<u64>();
        gone
    }

    fn empty(&self) -> bool {
        self.held.is_empty() && self.free.is_empty()
    }
}

static KEEP: Mutex<Keep<ID3D12Resource>> = Mutex::new(Keep::new());
static GIVEN: Condvar = Condvar::new();

/// Copies that took a buffer kept here, those that found none of their size, and buffers let go
/// unused.
static COUNTS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// Whether only the reference `buffer` holds it.
fn alone(buffer: &ID3D12Resource) -> bool {
    type Count = unsafe extern "system" fn(*mut std::ffi::c_void) -> u32;
    let raw = buffer.as_raw();
    // SAFETY: a live COM object: its first field is its table, whose second and third entries are
    // AddRef and Release; the reference taken is given back at once, and `buffer` keeps its own.
    unsafe {
        let table = *raw.cast::<*const [usize; 3]>();
        let [_, add, release] = *table;
        std::mem::transmute::<usize, Count>(add)(raw);
        std::mem::transmute::<usize, Count>(release)(raw) == 1
    }
}

/// Whether buffers are kept: asked for, and the thread that looks at them runs.
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let asked = !matches!(std::env::var("ROCKSTCHE_COPY_KEEP").as_deref().map(str::trim), Ok("0" | "off"));
        let on = asked && std::thread::Builder::new().name("rockstche kept copies".to_owned()).spawn(looks).is_ok();
        tracing::info!(on, "perf: the CPU-written copies let go are kept for the next of their size (ROCKSTCHE_COPY_KEEP)");
        on
    })
}

fn looks() {
    loop {
        let mut keep = KEEP.lock().unwrap_or_else(|e| e.into_inner());
        while keep.empty() {
            keep = GIVEN.wait(keep).unwrap_or_else(|e| e.into_inner());
        }
        let gone = keep.look(Instant::now(), alone);
        let waits = if keep.held.is_empty() { LOOK * 20 } else { LOOK };
        drop(keep);
        COUNTS[2].fetch_add(gone.len() as u64, Relaxed);
        for kept in gone {
            crate::shadow::mapped_gone(kept.counted);
            drop(kept.buffer);
        }
        std::thread::sleep(waits);
    }
}

/// A copy lets go of its buffer; `false` where it is not kept, and the caller does as before.
pub(crate) fn give(buffer: &ID3D12Resource, data: usize, size: u64, counted: u64) -> bool {
    if !on() {
        return false;
    }
    let kept = Kept { buffer: buffer.clone(), data, size, counted };
    let given = KEEP.lock().unwrap_or_else(|e| e.into_inner()).give(Instant::now(), kept);
    // (What was not kept is dropped with the lock let go.)
    if given.is_ok() {
        GIVEN.notify_one();
    }
    given.is_ok()
}

/// A buffer kept for a copy of `size` bytes, nobody else's now.
pub(crate) fn take(size: u64) -> Option<Kept> {
    if !on() {
        return None;
    }
    let kept = KEEP.lock().unwrap_or_else(|e| e.into_inner()).take(size);
    COUNTS[usize::from(kept.is_none())].fetch_add(1, Relaxed);
    kept
}

/// Zeroes a taken buffer past the first `len` of its bytes: its first upload writes those.
pub(crate) fn zero_rest(data: *mut u8, size: u64, len: u64) {
    if len < size {
        // SAFETY: the buffer's mapping, of `size` bytes, and nobody else's ([`take`]).
        unsafe { std::ptr::write_bytes(data.add(len as usize), 0, (size - len) as usize) };
    }
}

/// For the memory line: copies that took a kept buffer, those that found none, buffers let go
/// unused, and MB kept now.
pub(crate) fn figures() -> [u64; 4] {
    let [took, none, gone] = [0, 1, 2].map(|i| COUNTS[i].load(Relaxed));
    [took, none, gone, KEEP.lock().unwrap_or_else(|e| e.into_inner()).bytes >> 20]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(name: u32, size: u64) -> Kept<u32> {
        Kept { buffer: name, data: 0, size, counted: size }
    }

    #[test]
    fn a_buffer_is_given_out_only_once_nobody_else_holds_it_and_once() {
        let (mut k, now) = (Keep::new(), Instant::now());
        assert!(k.give(now, kept(7, 65536)).is_ok());
        assert!(k.take(65536).is_none(), "not looked at yet");
        assert!(k.look(now, |_| false).is_empty());
        assert!(k.take(65536).is_none(), "still held by a slot");
        assert!(k.look(now, |_| true).is_empty());
        assert!(k.take(131072).is_none(), "another size");
        assert_eq!(k.take(65536).map(|b| b.buffer), Some(7));
        assert!(k.take(65536).is_none() && k.empty() && k.bytes == 0);
    }

    #[test]
    fn what_is_kept_is_bounded_and_goes_in_time() {
        let (mut k, now) = (Keep::new(), Instant::now());
        assert!(k.give(now, kept(1, MOST)).is_ok());
        assert!(k.give(now, kept(2, 65536)).is_err());
        assert_eq!(k.look(now + LASTS, |_| false).len(), 1, "held by others for too long");
        assert!(k.give(now, kept(3, 65536)).is_ok());
        assert!(k.look(now, |_| true).is_empty());
        assert_eq!(k.look(now + LASTS, |_| true).len(), 1, "free for too long");
        assert!(k.empty() && k.bytes == 0);
    }
}
