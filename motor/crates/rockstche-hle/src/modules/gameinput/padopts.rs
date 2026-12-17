//! The F10 menu's options of the pad (`rockstche_game::settings::Target::Pad`), taking effect at
//! once: how strong a DualSense's triggers answer, the pad's vibration, the sticks' dead zones and
//! the DualSense's light.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use super::PadState;
use super::playstation::{Trigger, effect_off};

const ONE: u32 = 1.0f32.to_bits();
/// The strength of the left and of the right trigger's effects, 0 to 1.
static TRIGGERS: [AtomicU32; 2] = [const { AtomicU32::new(ONE) }; 2];
/// The vibration motors, times what the title asks for.
static VIBRATION: AtomicU32 = AtomicU32::new(ONE);
/// The dead zone of the left and of the right stick, as a part of its way.
static DEAD: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
/// 0: not chosen, 1: vibration, 2: resistance.
static FEEL: AtomicU32 = AtomicU32::new(0);
/// The light's colour with [`CHOSEN`], or 0: not chosen.
static LIGHT: AtomicU64 = AtomicU64::new(0);
const CHOSEN: u64 = 1 << 32;

fn get(a: &AtomicU32) -> f32 {
    f32::from_bits(a.load(Ordering::Relaxed))
}

/// An option of the menu: 0 and 1 the left and right trigger's strength, 2 the vibration, 3 and 4
/// the left and right stick's dead zone, 5 what a trigger's vibration feels like (0 vibration, 1
/// resistance), 6 the light (`0xRRGGBB`). `None`: the usual.
pub(crate) fn set(k: u8, value: Option<f64>) {
    let part = |usual: f32, top: f32| value.map_or(usual, |v| v as f32).clamp(0.0, top).to_bits();
    match k {
        0 | 1 => TRIGGERS[usize::from(k)].store(part(1.0, 1.0), Ordering::Relaxed),
        2 => VIBRATION.store(part(1.0, 1.5), Ordering::Relaxed),
        3 | 4 => DEAD[usize::from(k - 3)].store(part(0.0, 0.5), Ordering::Relaxed),
        5 => FEEL.store(value.map_or(0, |v| if v >= 0.5 { 2 } else { 1 }), Ordering::Relaxed),
        6 => LIGHT.store(value.map_or(0, |v| CHOSEN | (v as u64 & 0xFF_FFFF)), Ordering::Relaxed),
        _ => return,
    }
    if value.is_some() {
        tracing::info!(option = k, ?value, "pad: an option of the menu");
    }
}

/// A motor's speed as the menu has it.
pub(super) fn vibration(level: f32) -> f32 {
    (level * get(&VIBRATION)).clamp(0.0, 1.0)
}

/// Whether a trigger's vibration is a resistance instead; `None`: not chosen.
pub(super) fn resistance() -> Option<bool> {
    match FEEL.load(Ordering::Relaxed) {
        0 => None,
        n => Some(n == 2),
    }
}

/// The light's colour chosen in the menu.
pub(super) fn light() -> Option<[u8; 3]> {
    let l = LIGHT.load(Ordering::Relaxed);
    (l & CHOSEN != 0).then_some([(l >> 16) as u8, (l >> 8) as u8, l as u8])
}

/// The effect of trigger `side` (0 left, 1 right) as strong as the menu has it.
pub(super) fn trigger(side: usize, effect: Trigger) -> Trigger {
    weaker(effect, get(&TRIGGERS[side]))
}

/// `effect` with the force of each of its zones times `by`. The zones' forces are three bits each
/// from byte 3 on, 0 to 7 for 1 to 8, for the zones of the mask in bytes 1 and 2.
fn weaker(mut effect: Trigger, by: f32) -> Trigger {
    if by >= 1.0 || !matches!(effect[0], 0x21 | 0x25 | 0x26) {
        return effect;
    }
    if by <= 0.0 {
        return effect_off();
    }
    let mask = u16::from_le_bytes([effect[1], effect[2]]);
    let forces = u32::from_le_bytes([effect[3], effect[4], effect[5], effect[6]]);
    let mut less = 0u32;
    for zone in (0..10).filter(|z| mask & 1 << z != 0) {
        let force = (forces >> (3 * zone) & 7) + 1;
        less |= ((force as f32 * by).round().max(1.0) as u32 - 1) << (3 * zone);
    }
    effect[3..7].copy_from_slice(&less.to_le_bytes());
    effect
}

/// The pad with the sticks' dead zones taken out.
pub(super) fn sticks(mut pad: PadState) -> PadState {
    (pad.left_x, pad.left_y) = without(pad.left_x, pad.left_y, get(&DEAD[0]));
    (pad.right_x, pad.right_y) = without(pad.right_x, pad.right_y, get(&DEAD[1]));
    pad
}

/// A stick's place with the part `dead` of its way around the middle at rest, and the rest of the
/// way stretched so that it still goes from 0 to 1.
fn without(x: f32, y: f32, dead: f32) -> (f32, f32) {
    if dead <= 0.0 {
        return (x, y);
    }
    let far = x.hypot(y);
    if far <= dead {
        return (0.0, 0.0);
    }
    // (A corner is farther than 1; it stays where it is.)
    let by = if far >= 1.0 { 1.0 } else { (far - dead) / (1.0 - dead) / far };
    (x * by, y * by)
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::playstation::encode_multi_position;

    #[test]
    fn a_trigger_gets_weaker_in_its_own_zones_only() {
        let full = encode_multi_position(0x21, [0, 0, 8, 8, 4, 1, 0, 0, 0, 0], 0);
        assert_eq!(weaker(full, 1.0), full);
        assert_eq!(weaker(full, 0.5), encode_multi_position(0x21, [0, 0, 4, 4, 2, 1, 0, 0, 0, 0], 0));
        assert_eq!(weaker(full, 0.0), effect_off());
        // Nothing to send stays nothing to send, and off stays off.
        assert_eq!(weaker([0; 11], 0.0), [0; 11]);
        assert_eq!(weaker(effect_off(), 0.5), effect_off());
        // A vibration keeps its frequency.
        assert_eq!(weaker(encode_multi_position(0x26, [8; 10], 40), 0.4)[9], 40);
    }

    #[test]
    fn a_dead_zone_holds_the_middle_and_keeps_the_whole_way() {
        assert_eq!(without(0.08, 0.0, 0.0), (0.08, 0.0));
        assert_eq!(without(0.06, -0.06, 0.1), (0.0, 0.0));
        assert_eq!(without(1.0, 0.0, 0.1), (1.0, 0.0));
        assert_eq!(without(0.9, 0.9, 0.2), (0.9, 0.9));
        let (x, y) = without(0.0, -0.55, 0.1);
        assert!(x == 0.0 && (y + 0.5).abs() < 1e-5);
        // It grows without a jump from the zone's edge on.
        assert!(without(0.101, 0.0, 0.1).0 < 0.01);
    }
}
