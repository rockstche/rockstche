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
/// Says that [`prepare`] took the glass's programs out of the file once.
const GLASS_MARK: &str = "no-live-quads-glass.txt";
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

/// The forms of translation of this host ([`forms`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Forms {
    /// `rockstche_shader::emit::slot_kinds`: on RX 6000 and 9000 cards, and AMD cards the table
    /// does not know, as the list. `ROCKSTCHE_SLOT_KINDS` (0, 1) decides on any card.
    pub slot_kinds: bool,
    /// `rockstche_shader::emit::kills_go_on`: on RX 9000 cards. `ROCKSTCHE_KILLS_GO_ON` (0, 1)
    /// decides on any AMD card.
    pub kills_go_on: bool,
}

/// [`Forms`] of an AMD card (`amd`) of `generation`, with the user's word.
pub fn forms(amd: bool, generation: Option<AmdGen>) -> Forms {
    let asked = |name: &str| std::env::var(name).ok();
    forms_for(amd, generation, asked("ROCKSTCHE_SLOT_KINDS").as_deref(), asked("ROCKSTCHE_KILLS_GO_ON").as_deref())
}

fn forms_for(amd: bool, generation: Option<AmdGen>, kinds: Option<&str>, kills: Option<&str>) -> Forms {
    let word = |v: Option<&str>, unset: bool| match v.map(str::trim) {
        Some("0" | "off") => false,
        Some("1" | "on") => true,
        _ => unset,
    };
    Forms {
        slot_kinds: word(kinds, amd && !matches!(generation, Some(AmdGen::Rdna1 | AmdGen::Rdna3))),
        kills_go_on: amd && word(kills, generation == Some(AmdGen::Rdna4)),
    }
}

/// `old`'s programs and the list's, each once, one a line; `None` where that is what `old` has.
/// `glass`: the list goes in without the two of glass and lamps
/// ([`rockstche_shader::emit::GLASS_KEEPS`]); `strip`: `old`'s own of the two go out as well, put
/// there by the list of an earlier version.
fn merged(old: &str, glass: bool, strip: bool) -> Option<(String, usize)> {
    let keeps = |l: &str| u64::from_str_radix(l, 16).is_ok_and(|h| rockstche_shader::emit::GLASS_KEEPS.contains(&h));
    let have: std::collections::BTreeSet<&str> = old.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let all: std::collections::BTreeSet<&str> = have
        .iter()
        .copied()
        .filter(|l| !(strip && keeps(l)))
        .chain(LIST.lines().filter(|l| !(glass && keeps(l))))
        .collect();
    let new = all.difference(&have).count();
    (all != have).then(|| (all.into_iter().map(|h| format!("{h}\n")).collect(), new))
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
    // On RX 9000 the glass's two are taken out once: named again after that, a removal did it.
    let glass = generation(device) == Some(AmdGen::Rdna4);
    let mark = dir.join(GLASS_MARK);
    let strip = glass && !mark.exists();
    let merged = merged(&std::fs::read_to_string(&path).unwrap_or_default(), glass, strip);
    let marked = |()| if strip { std::fs::write(&mark, "") } else { Ok(()) };
    let Some((text, new)) = merged else {
        let _ = std::fs::create_dir_all(dir).and_then(marked);
        return;
    };
    let written = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&path, text)).and_then(marked);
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
    fn the_forms_are_of_rx_9000_and_leave_rx_7000_and_nvidia_as_they_were() {
        let f = |amd, g| forms_for(amd, g, None, None);
        assert_eq!(f(true, Some(AmdGen::Rdna4)), Forms { slot_kinds: true, kills_go_on: true });
        assert_eq!(f(true, Some(AmdGen::Rdna2)), Forms { slot_kinds: true, kills_go_on: false });
        assert_eq!(f(true, None), Forms { slot_kinds: true, kills_go_on: false });
        for (amd, g) in [(true, Some(AmdGen::Rdna3)), (true, Some(AmdGen::Rdna1)), (false, None)] {
            assert_eq!(f(amd, g), Forms { slot_kinds: false, kills_go_on: false });
        }
        assert!(forms_for(true, Some(AmdGen::Rdna3), Some("1"), Some("1")) == Forms { slot_kinds: true, kills_go_on: true });
        assert!(forms_for(true, Some(AmdGen::Rdna4), Some("0"), Some("0")) == Forms { slot_kinds: false, kills_go_on: false });
        assert!(!forms_for(false, None, None, Some("1")).kills_go_on);
    }

    #[test]
    fn the_list_is_of_hashes_in_order_and_goes_in_once() {
        let l: Vec<&str> = LIST.lines().collect();
        assert!(l.len() > 100 && l.windows(2).all(|w| w[0] < w[1]));
        assert!(l.iter().all(|h| h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit())));
        for named in ["35dff73759428365", "b37565055f2f7d3b"] {
            assert!(l.contains(&named), "{named}");
        }
        let (text, new) = merged("659fe9cae59dbd88\n0000000000000001\n", false, false).unwrap();
        assert!(new <= l.len() && text.contains("0000000000000001"));
        assert!(merged(&text, false, false).is_none());
        // RX 9000: the glass's two go out once, and stay in where a removal named them later.
        let (without, _) = merged(&text, true, true).unwrap();
        assert_eq!(without.lines().count() + 2, text.lines().count());
        assert!(!without.contains("35dff73759428365") && without.contains("0000000000000001"));
        assert!(merged(&without, true, false).is_none());
        let named = format!("{without}35dff73759428365\n");
        assert!(merged(&named, true, false).is_none());
    }
}
