//! The pixel programs an RX 6000 or an RX 9000 card translates with their killed lanes leaving at
//! the kill (`rockstche_shader::emit`, `ROCKSTCHE_NO_LIVE_QUADS`), from the first start on.
//!
//! The other form of a kill (the lanes of a quad asked with `QuadReadLaneAt`) makes AMD's driver
//! lose the device where the city comes up: a page fault at an address inside no allocation,
//! 0x887A0006. Seen on an RX 6750 XT, and made here at every start on a Ryzen 7000's own graphics
//! (RDNA 2, the same driver, 32.0.21045.29003): ten runs of ten ended there with three programs
//! in the safe form, and the city stayed up with all the pixel programs of those runs in it.
//!
//! The list (`killsafe.txt`) is every program of that form in a pipeline cache of many hours of
//! play. It is put into the file of the learned programs, which the translation cache keys program
//! by program: what a player has made of all the others stays as it is.
//!
//! Not on RX 7000: it does not fail there with the default list, and glass and lamps draw too
//! bright in the safe form. `ROCKSTCHE_KILL_SAFE=0` leaves the list out, `1` takes it on any AMD card.

use std::path::Path;

use crate::amdgen::{AmdGen, generation};

const LIST: &str = include_str!("killsafe.txt");
/// `crate::shader_cache`'s file of learned programs.
const LEARNED: &str = "no-live-quads-learned.txt";
const AMD: u32 = 0x1002;

/// Whether the card takes the list: an RX 6000 or 9000, and an AMD card the table does not know
/// (the graphics of a processor: RDNA 2 in those of 2022 on).
fn takes(asked: Option<&str>, vendor: u32, device: u32) -> bool {
    match asked.map(str::trim) {
        Some("0" | "off") => false,
        _ if vendor != AMD => false,
        Some("1" | "on") => true,
        _ => !matches!(generation(device), Some(AmdGen::Rdna1 | AmdGen::Rdna3)),
    }
}

/// `old`'s programs and the list's, each once, one a line; `None` where nothing is new.
fn merged(old: &str) -> Option<(String, usize)> {
    let have: std::collections::BTreeSet<&str> = old.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let all: std::collections::BTreeSet<&str> = have.iter().copied().chain(LIST.lines()).collect();
    let new = all.len() - have.len();
    (new != 0).then(|| (all.into_iter().map(|h| format!("{h}\n")).collect(), new))
}

/// Puts the list into `dir`'s file of learned programs if the card the device will be made on
/// takes it. Call before the shader cache is opened (it reads the file once).
pub fn prepare(dir: &Path) {
    if std::env::var_os("ROCKSTCHE_NO_LIVE_QUADS").is_some() {
        return;
    }
    let Some((vendor, device)) = crate::host::card_to_come() else { return };
    if !takes(std::env::var("ROCKSTCHE_KILL_SAFE").ok().as_deref(), vendor, device) {
        return;
    }
    let path = dir.join(LEARNED);
    let Some((text, new)) = merged(&std::fs::read_to_string(&path).unwrap_or_default()) else { return };
    let written = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&path, text));
    match written {
        Ok(()) => tracing::info!(new, "shader translation: the programs AMD's driver loses the card at are made in the safe form on this card"),
        Err(e) => tracing::warn!("shader translation: the list of the safe form not written: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rx_6000_and_9000_take_the_list_and_rx_7000_does_not() {
        for device in [0x73df, 0x73ff, 0x73a5, 0x7590, 0x7550, 0x13c0] {
            assert!(takes(None, AMD, device), "{device:#x}");
            assert!(!takes(Some("0"), AMD, device));
            assert!(!takes(None, 0x10de, device));
        }
        for device in [0x747e, 0x7480, 0x744c, 0x731f] {
            assert!(!takes(None, AMD, device), "{device:#x}");
            assert!(takes(Some("1"), AMD, device));
        }
    }

    #[test]
    fn the_list_is_of_hashes_in_order_and_goes_in_once() {
        let l: Vec<&str> = LIST.lines().collect();
        assert!(l.len() > 100 && l.windows(2).all(|w| w[0] < w[1]));
        assert!(l.iter().all(|h| h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit())));
        for named in ["35dff73759428365", "b37565055f2f7d3b"] {
            assert!(l.contains(&named), "{named}");
        }
        let (text, new) = merged("659fe9cae59dbd88\n0000000000000001\n").unwrap();
        assert!(new <= l.len() && text.contains("0000000000000001"));
        assert!(merged(&text).is_none());
    }
}
