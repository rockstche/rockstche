//! How evenly the pictures of frame generation that we show reach the
//! screen, which the title's own present times do not say: one line in the
//! log every five seconds while they are shown, in release builds too.
//!
//! The times between them are taken twice: where their Presents return, and
//! where the card runs the lists that put them into the swap chain's
//! buffers ([`Stamps`]). The second is what the screen follows: such a list
//! waits behind whatever the title sent before it.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_QUERY_HEAP_DESC, D3D12_QUERY_HEAP_TYPE_TIMESTAMP, D3D12_QUERY_TYPE_TIMESTAMP, D3D12_RANGE,
    ID3D12GraphicsCommandList, ID3D12QueryHeap, ID3D12Resource,
};

use super::held;
use crate::host::Host;

/// The time from one line to the next.
const EVERY: Duration = Duration::from_secs(5);

/// A longer time between two pictures is a pause (a menu, a loading
/// screen), not a step between them.
const PAUSE_US: u64 = 250_000;

/// Timestamps in turn: more than the lists on their way to the card at once.
const PLACES: u32 = 64;

/// What was seen since the last line.
struct Seen {
    since: Instant,
    last: Option<Instant>,
    /// Between the returns of two Presents, and between two of the card's
    /// lists, in microseconds.
    between: Vec<u32>,
    on_card: Vec<u32>,
    generated: u32,
    late: u64,
    let_go: u64,
    present_us: u64,
    longest_present_us: u64,
    stood: u32,
    stood_us: u64,
}

impl Seen {
    fn new(since: Instant, last: Option<Instant>) -> Seen {
        Seen {
            since,
            last,
            between: Vec::new(),
            on_card: Vec::new(),
            generated: 0,
            late: 0,
            let_go: 0,
            present_us: 0,
            longest_present_us: 0,
            stood: 0,
            stood_us: 0,
        }
    }
}

static SEEN: Mutex<Option<Seen>> = Mutex::new(None);

fn note(add: impl FnOnce(&mut Seen)) {
    if let Some(seen) = held(&SEEN).as_mut() {
        add(seen);
    }
}

/// The title's next frame came: generated pictures let go before they were
/// shown, and the title's own shown after its time.
pub(super) fn missed(let_go: u64, late: u64) {
    if let_go != 0 || late != 0 {
        note(|seen| {
            seen.let_go += let_go;
            seen.late += late;
        });
    }
}

/// The title's present waited `took` for the card.
pub(super) fn stood(took: Duration) {
    if !took.is_zero() {
        note(|seen| {
            seen.stood += 1;
            seen.stood_us += took.as_micros() as u64;
        });
    }
}

/// How the times between pictures spread, in milliseconds.
#[derive(Debug, PartialEq)]
struct Spread {
    shortest: f64,
    median: f64,
    most: f64,
    longest: f64,
}

impl Spread {
    /// None for less than two times.
    fn of(times: &mut [u32]) -> Option<Spread> {
        if times.len() < 2 {
            return None;
        }
        times.sort_unstable();
        let at = |share: f64| f64::from(times[((times.len() - 1) as f64 * share).round() as usize]) / 1e3;
        Some(Spread { shortest: at(0.0), median: at(0.5), most: at(0.95), longest: at(1.0) })
    }
}

impl std::fmt::Display for Spread {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Spread { shortest, median, most, longest } = self;
        write!(f, "shortest {shortest:.1} ms, median {median:.1}, 95th percentile {most:.1}, longest {longest:.1}")
    }
}

/// A picture was presented: its Present took `took` and returned at `returned`.
pub(super) fn shown(returned: Instant, took: Duration, generated: bool) {
    let mut held = held(&SEEN);
    let seen = held.get_or_insert_with(|| Seen::new(returned, None));
    if let Some(last) = seen.last.replace(returned) {
        let us = returned.saturating_duration_since(last).as_micros() as u64;
        if us < PAUSE_US {
            seen.between.push(us as u32);
        }
    }
    seen.generated += u32::from(generated);
    let us = took.as_micros() as u64;
    seen.present_us += us;
    seen.longest_present_us = seen.longest_present_us.max(us);
    let seconds = returned.saturating_duration_since(seen.since).as_secs_f64();
    if seconds < EVERY.as_secs_f64() {
        return;
    }
    let mut seen = std::mem::replace(seen, Seen::new(returned, Some(returned)));
    drop(held);
    let pictures = seen.between.len();
    let Some(between) = Spread::of(&mut seen.between) else { return };
    let under = seen.between.iter().filter(|&&us| us < 8_000).count();
    let over = seen.between.iter().filter(|&&us| us > 25_000).count();
    let on_card = Spread::of(&mut seen.on_card).map_or_else(|| "not measured".to_owned(), |spread| spread.to_string());
    let mean_ms = |us: u64, of: usize| if of == 0 { 0.0 } else { us as f64 / of as f64 / 1e3 };
    tracing::info!(
        "frame generation: pictures shown {:.1} a second, {:.1} of them generated; between them {between}; {under} of \
         {pictures} under 8 ms, {over} over 25 ms; on the card {on_card}; {} of the title's own shown late, {} \
         generated let go; our Present {:.2} ms mean, {:.1} longest; the title waited for the card {} times, {:.1} ms \
         mean",
        pictures as f64 / seconds,
        f64::from(seen.generated) / seconds,
        seen.late,
        seen.let_go,
        mean_ms(seen.present_us, pictures),
        seen.longest_present_us as f64 / 1e3,
        seen.stood,
        mean_ms(seen.stood_us, seen.stood as usize),
    );
}

/// When the card ran the lists that put our pictures into the swap chain's
/// buffers: a timestamp at the end of each, read once it has run.
pub(super) struct Stamps {
    heap: ID3D12QueryHeap,
    back: ID3D12Resource,
    ticks_a_second: u64,
    next: u32,
    /// The lists sent and not yet read: our fence's value behind each, and
    /// the place of its timestamp.
    flying: VecDeque<(u64, u32)>,
    last: Option<u64>,
}

impl Stamps {
    pub(super) fn new(host: &Host) -> Option<Stamps> {
        let ticks_a_second = host.graphics_timestamp_frequency()?;
        let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: PLACES, NodeMask: 0 };
        let mut heap = None;
        // SAFETY: a heap of timestamps of ours.
        unsafe { host.device.CreateQueryHeap(&desc, &mut heap) }.ok()?;
        Some(Stamps {
            heap: heap?,
            back: host.read_back_buffer(crate::hostmem::Pool::ReadBack, u64::from(PLACES) * 8)?,
            ticks_a_second,
            next: 0,
            flying: VecDeque::new(),
            last: None,
        })
    }

    /// Records the end of a list that shows a picture.
    pub(super) fn record(&self, list: &ID3D12GraphicsCommandList) {
        if self.flying.len() >= PLACES as usize {
            return;
        }
        // SAFETY: an open list; no list on its way names this place.
        unsafe {
            list.EndQuery(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, self.next);
            let to = u64::from(self.next) * 8;
            list.ResolveQueryData(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, self.next, 1, &self.back, to);
        }
    }

    /// The list last recorded into was sent; our fence has `value` behind it.
    pub(super) fn sent(&mut self, value: u64) {
        if self.flying.len() < PLACES as usize {
            self.flying.push_back((value, self.next));
            self.next = (self.next + 1) % PLACES;
        }
    }

    /// Reads the timestamps of the lists that had run when our fence was at `done`.
    pub(super) fn read(&mut self, done: u64) {
        while let Some((_, place)) = self.flying.pop_front_if(|(value, _)| *value <= done) {
            let Some(at) = self.ticks(place) else { continue };
            let Some(us) = self.last.replace(at).and_then(|last| between_us(last, at, self.ticks_a_second)) else { continue };
            note(|seen| seen.on_card.push(us));
        }
    }

    fn ticks(&self, place: u32) -> Option<u64> {
        let from = place as usize * 8;
        let range = D3D12_RANGE { Begin: from, End: from + 8 };
        let mut data = std::ptr::null_mut();
        // SAFETY: the list that wrote this place of our buffer has run.
        unsafe {
            self.back.Map(0, Some(&range), Some(&mut data)).ok()?;
            let ticks = (!data.is_null()).then(|| data.cast::<u8>().add(from).cast::<u64>().read_unaligned());
            self.back.Unmap(0, Some(&D3D12_RANGE::default()));
            ticks
        }
    }
}

/// The time between two of the card's timestamps; none over a pause.
fn between_us(last: u64, at: u64, ticks_a_second: u64) -> Option<u32> {
    let us = u128::from(at.checked_sub(last)?) * 1_000_000 / u128::from(ticks_a_second);
    (us < u128::from(PAUSE_US)).then_some(us as u32)
}

#[cfg(test)]
mod tests {
    use super::{Spread, between_us};

    #[test]
    fn a_spread_names_the_ends_and_the_middle() {
        assert_eq!(Spread::of(&mut []), None);
        assert_eq!(Spread::of(&mut [16_000]), None);
        let mut times: Vec<u32> = (1..=101).rev().map(|ms| ms * 1000).collect();
        let spread = Spread::of(&mut times).unwrap();
        assert_eq!(spread, Spread { shortest: 1.0, median: 51.0, most: 96.0, longest: 101.0 });
        assert_eq!(spread.to_string(), "shortest 1.0 ms, median 51.0, 95th percentile 96.0, longest 101.0");
    }

    #[test]
    fn the_cards_time_between_two_pictures_leaves_pauses_out() {
        assert_eq!(between_us(0, 1_600_000, 100_000_000), Some(16_000));
        assert_eq!(between_us(5, 5, 100_000_000), Some(0));
        assert_eq!(between_us(6, 5, 100_000_000), None);
        assert_eq!(between_us(0, 100_000_000, 100_000_000), None);
    }
}
