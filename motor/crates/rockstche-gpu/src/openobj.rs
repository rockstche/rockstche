//! Which pages of an object the title wrote since they last went up.
//!
//! An object a list used under an open write lock goes up ahead of each
//! submission of such a list (`crate::bufobj`): several times a frame, whole,
//! with hardly any of its bytes changed since the last. Its memory is
//! write-watched, so from its second time on only the pages written since are
//! read and sent. The pages are asked for before they are read: one written
//! while it is read is found written by the next asking. Objects whose memory
//! the kernel does not watch, and small ones, go up whole as before.
//! `ROCKSTCHE_OPEN_DELTA=0`: every upload is whole.

use crate::watch::PAGE;
use std::sync::OnceLock;

/// Objects shorter than this go up whole: the asking would cost as much.
const LEAST: usize = 256 << 10;

/// Whether only what was written goes up now (with
/// `ROCKSTCHE_TEX_SPREAD=compare`, not in the stretches measured the way it was).
pub(crate) fn on() -> bool {
    static SET: OnceLock<bool> = OnceLock::new();
    *SET.get_or_init(|| {
        let on = !matches!(std::env::var("ROCKSTCHE_OPEN_DELTA").ok().as_deref().map(str::trim), Some("0"));
        tracing::info!(on, "buffer objects: only the pages written go up at a submission (ROCKSTCHE_OPEN_DELTA)");
        on
    }) && crate::texevents::spread()
}

/// Per page of an object's title memory, the asking (`crate::watch`) before
/// which its bytes on the card were read; 0: not known.
#[derive(Default)]
pub(crate) struct Sent(Vec<u64>);

impl Sent {
    /// The runs `[from, to)` of an object of `len` bytes at `start`, as offsets
    /// in it, to send for the asking `now` that found `written` (page, last
    /// asking that found it written); they count as sent with it.
    fn stale(&mut self, start: usize, len: usize, now: u64, written: &[(usize, u64)]) -> Vec<(usize, usize)> {
        let (first, last) = (start / PAGE, (start + len).div_ceil(PAGE));
        self.0.resize(last - first, 0);
        let mut writes = written.iter().skip_while(|w| w.0 < first).peekable();
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for (page, sent) in (first..last).zip(&mut self.0) {
            let wrote = writes.next_if(|w| w.0 == page).map_or(0, |w| w.1);
            if *sent != 0 && wrote <= *sent {
                continue;
            }
            *sent = now;
            let (from, to) = ((page * PAGE).max(start) - start, ((page + 1) * PAGE).min(start + len) - start);
            match runs.last_mut() {
                Some(r) if r.1 == from => r.1 = to,
                _ => runs.push((from, to)),
            }
        }
        runs
    }

    /// Sends into `into` (the object's copy, written by the CPU in the card's
    /// memory) the pages of the title memory at `start` written since they last
    /// went up; the bytes sent. None, with nothing known any more, where the
    /// kernel does not say or a page is not readable: the caller sends it whole.
    pub(crate) fn send(&mut self, start: usize, into: &mut [u8]) -> Option<usize> {
        let asked = (into.len() >= LEAST).then(|| crate::watch::watched_writes(start, start + into.len())).flatten();
        let sent = asked.and_then(|(now, written)| {
            let runs = self.stale(start, into.len(), now, &written);
            let mut bytes = 0;
            for (from, to) in runs {
                if !crate::host::read_title((start + from) as *const u8, &mut into[from..to]) {
                    return None;
                }
                bytes += to - from;
            }
            Some(bytes)
        });
        if sent.is_none() {
            self.forget();
        }
        sent
    }

    pub(crate) fn forget(&mut self) {
        self.0.clear();
    }

    pub(crate) fn known(&self) -> bool {
        !self.0.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pages_written_since_go_up() {
        let start = 10 * PAGE + 256;
        let len = 4 * PAGE;
        let mut sent = Sent::default();
        // The first time all of it, whatever is known written.
        assert_eq!(sent.stale(start, len, 5, &[(11, 2)]), [(0, len)]);
        assert_eq!(sent.stale(start, len, 6, &[(11, 2)]), []);
        // Found written by this asking, or by another's since; the ends in part.
        assert_eq!(sent.stale(start, len, 9, &[(10, 9), (11, 2), (12, 8), (13, 9)]), [(0, PAGE - 256), (2 * PAGE - 256, 4 * PAGE - 256)]);
        assert_eq!(sent.stale(start, len, 10, &[(10, 9), (12, 8), (13, 9), (14, 10)]), [(4 * PAGE - 256, len)]);
        sent.forget();
        assert_eq!(sent.stale(start, len, 11, &[]), [(0, len)]);
    }

    /// Real write-watched memory: what is written between two sends, and only
    /// its pages, reaches the copy.
    #[test]
    fn the_copy_ends_as_a_whole_upload_leaves_it() {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree};
        const MEM_WRITE_WATCH: u32 = 0x20_0000;
        let len = 8 * PAGE;
        // SAFETY: memory of our own, given back at the end.
        let at = unsafe { VirtualAlloc(std::ptr::null(), len, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE) } as *mut u8;
        assert!(!at.is_null());
        // SAFETY: as above, `len` bytes, no other user.
        let title = || unsafe { std::slice::from_raw_parts_mut(at, len) };
        title().iter_mut().enumerate().for_each(|(i, b)| *b = (i * 31 >> 3) as u8);
        let mut card = vec![0xAA; len];
        let mut sent = Sent::default();
        assert_eq!(sent.send(at as usize, &mut card), Some(len));
        assert!(card == title());
        assert_eq!(sent.send(at as usize, &mut card), Some(0));
        title()[3 * PAGE + 9] ^= 1;
        title()[len - 1] ^= 1;
        // Another copy's asking takes the kernel's marks first.
        crate::watch::writes(at as usize, at as usize + len);
        assert_eq!(sent.send(at as usize, &mut card), Some(2 * PAGE));
        assert!(card == title());
        // SAFETY: the reservation made above.
        unsafe { VirtualFree(at.cast(), 0, MEM_RELEASE) };
    }
}
