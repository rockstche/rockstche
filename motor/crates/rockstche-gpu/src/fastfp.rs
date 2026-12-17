//! The full fast-math form of float arithmetic on RX 9000 cards.
//!
//! On AMD the translation leaves two fast-math flags out (`rockstche_shader::emit::amd_strict_fp`):
//! with them indirect light came out as black patches on RX 6000 and 7000 cards. RX 9000 cards take
//! the full form here. `ROCKSTCHE_AMD_FAST_FP` (0, 1) is the user's word on any card and is left
//! alone; `ROCKSTCHE_FAST_FP_9000=0` keeps the safe form, with the translations made in it, on these
//! cards too (the safe mode sets it).

use crate::amdgen::{AmdGen, generation};

const SWITCH: &str = "ROCKSTCHE_AMD_FAST_FP";
const AMD: u32 = 0x1002;

/// Whether the full form is turned on for the card: `asked` is [`SWITCH`]'s value, `ours`
/// `ROCKSTCHE_FAST_FP_9000`'s.
fn takes(asked: Option<&str>, ours: Option<&str>, vendor: u32, device: u32) -> bool {
    asked.is_none_or(|a| a.trim().is_empty())
        && !matches!(ours.map(str::trim), Some("0" | "off"))
        && vendor == AMD
        && generation(device) == Some(AmdGen::Rdna4)
}

/// Sets [`SWITCH`] for the card the device will be made on. Call before the shader cache is opened:
/// the translator reads the switch once, and it is part of the cache's key.
pub fn prepare() {
    let Some((vendor, device)) = crate::host::card_to_come() else { return };
    let (asked, ours) = (std::env::var(SWITCH).ok(), std::env::var("ROCKSTCHE_FAST_FP_9000").ok());
    if takes(asked.as_deref(), ours.as_deref(), vendor, device) {
        // SAFETY: at the run's start, before any translation and before the title's threads.
        unsafe { std::env::set_var(SWITCH, "1") };
        tracing::info!("shader translation: the full fast-math form on this RX 9000 card (ROCKSTCHE_FAST_FP_9000=0 keeps the safe form)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_rx_9000_takes_the_full_form_unasked() {
        for device in [0x7550, 0x7590] {
            assert!(takes(None, None, AMD, device), "{device:#x}");
            assert!(takes(Some(" "), Some("1"), AMD, device));
            assert!(!takes(None, Some("0"), AMD, device));
            assert!(!takes(Some("0"), None, AMD, device));
            assert!(!takes(None, None, 0x10de, device));
        }
        // RX 7800 XT, 7600, 7900 XTX, 6700 XT, 5700 XT, a processor's graphics.
        for device in [0x747e, 0x7480, 0x744c, 0x73df, 0x731f, 0x13c0] {
            assert!(!takes(None, None, AMD, device), "{device:#x}");
        }
    }
}
