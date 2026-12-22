//! Samplers as the host describes them, from the console's sampler
//! description (`CreateSamplerX`), which names the hardware's sampler
//! fields. (Immediate samplers in shader code come decoded with the
//! translation.)

use windows::Win32::Graphics::Direct3D12::*;

/// The fields both forms share.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Fields {
    /// Point 0, bilinear 1, anisotropic point 2, anisotropic bilinear 3.
    mag: u32,
    min: u32,
    /// None 0, point 1, linear 2.
    mip: u32,
    /// Plain 0, minimum 1, maximum 2.
    mode: u32,
    /// Host address modes.
    address: [u32; 3],
    anisotropy: u32,
    /// Host comparison function.
    compare: u32,
    min_lod: f32,
    max_lod: f32,
    bias: f32,
    border: [f32; 4],
}

impl Fields {
    fn host(&self) -> D3D12_SAMPLER_DESC {
        let linear = |f: u32| u32::from(f == 1 || f == 3);
        // Anisotropic point with one tap reads one texel: a point sampler.
        let one_tap = self.mag == 2 && self.min == 2 && self.anisotropy <= 1;
        let aniso = !one_tap && (self.mag >= 2 || self.min >= 2);
        // The console compares when the instruction says so, with the
        // sampler's function; the host needs a comparison sampler for that.
        // A sampler given a real test (less ... greater-or-equal) is one;
        // never, always and none are plain samplers.
        const LESS: u32 = 2;
        const GREATER_EQUAL: u32 = 7;
        let compares = (LESS..=GREATER_EQUAL).contains(&self.compare);
        let reduction = match self.mode {
            1 => 2,
            2 => 3,
            _ => u32::from(compares),
        };
        let filter = if aniso {
            0x55
        } else {
            linear(self.min) << 4 | linear(self.mag) << 2 | u32::from(self.mip == 2)
        };
        D3D12_SAMPLER_DESC {
            Filter: D3D12_FILTER((reduction << 7 | filter) as i32),
            AddressU: D3D12_TEXTURE_ADDRESS_MODE(self.address[0] as i32),
            AddressV: D3D12_TEXTURE_ADDRESS_MODE(self.address[1] as i32),
            AddressW: D3D12_TEXTURE_ADDRESS_MODE(self.address[2] as i32),
            MipLODBias: self.bias,
            MaxAnisotropy: if aniso {
                raised_anisotropy(reduction << 7 | filter, self.anisotropy).clamp(1, 16)
            } else {
                1
            },
            ComparisonFunc: D3D12_COMPARISON_FUNC(self.compare.max(1) as i32),
            BorderColor: self.border,
            MinLOD: self.min_lod,
            // Without a mip filter the console samples mip 0 only.
            MaxLOD: if self.mip == 0 {
                self.min_lod
            } else {
                self.max_lod
            },
        }
    }
}

/// `ROCKSTCHE_ANISOTROPY` (2 to 16): a sampler the title made anisotropic and
/// plain (no comparison, minimum or maximum) filters with at least this, so the
/// ground and the roads stay sharp at an angle. Unset or another value: the
/// title's own. Read once, at the first sampler made.
/// Adapted from another port of the same code, GPL-3.
pub(crate) fn raised_anisotropy(filter: u32, anisotropy: u32) -> u32 {
    static AT_LEAST: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    let at_least = *AT_LEAST.get_or_init(|| {
        let at_least = anisotropy_asked(std::env::var("ROCKSTCHE_ANISOTROPY").ok().as_deref());
        tracing::info!(at_least, "samplers: anisotropic samplers filter with at least this (0: the title's own; ROCKSTCHE_ANISOTROPY)");
        at_least
    });
    raised(filter, anisotropy, at_least)
}

/// The least anisotropy a switch's text asks for (0: the title's own).
fn anisotropy_asked(text: Option<&str>) -> u32 {
    text.map_or("", str::trim)
        .trim_end_matches(['x', 'X'])
        .parse::<u32>()
        .ok()
        .filter(|n| (2..=16).contains(n))
        .unwrap_or(0)
}

/// [`raised_anisotropy`] for a given `at_least` (0: off).
fn raised(filter: u32, anisotropy: u32, at_least: u32) -> u32 {
    // Anisotropic with a linear or a point mip filter, plain reduction.
    if at_least == 0 || !matches!(filter, 0x55 | 0x54) {
        return anisotropy;
    }
    anisotropy.max(at_least).min(16)
}

/// `ROCKSTCHE_TEXTURE_SHARPNESS`: what becomes of the level bias the title sets for its
/// upscaler (`log2(render / output) - 1`, its samplers' second bias). `sharp` (default): as
/// given. `soft`: one level softer, so that gratings and fabric shimmer less. `off`: none.
/// A positive one is a sampler's own blur and stays unless off.
/// Adapted from another port of the same code, GPL-3.
fn upscaler_bias(given: f32) -> f32 {
    static MODE: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
    let mode = *MODE.get_or_init(|| {
        let mode = sharpness_asked(std::env::var("ROCKSTCHE_TEXTURE_SHARPNESS").ok().as_deref());
        tracing::info!(mode, "samplers: the title's upscaler level bias (0 sharp, 1 soft, 2 off; ROCKSTCHE_TEXTURE_SHARPNESS)");
        mode
    });
    biased(given, mode)
}

fn sharpness_asked(text: Option<&str>) -> u8 {
    match text.map(|t| t.trim().to_ascii_lowercase()).as_deref() {
        Some("soft") => 1,
        Some("off" | "0") => 2,
        _ => 0,
    }
}

fn biased(given: f32, mode: u8) -> f32 {
    match mode {
        2 => 0.0,
        1 if given.is_finite() && given < 0.0 => (given + 1.0).min(0.0),
        _ => given,
    }
}

/// The console adds a second level bias to the first (a signed 1.4 field, -2 to
/// 31/16); left out, textures that rely on it are sampled a level too blurry.
/// Adapted from another port of the same code, GPL-3.
fn level_bias(primary: f32, secondary: f32) -> f32 {
    let finite = |v: f32| if v.is_finite() { v } else { 0.0 };
    let primary = finite(primary);
    let secondary = finite(secondary).clamp(-2.0, 31.0 / 16.0);
    let sum = if secondary == 0.0 { primary } else { primary + secondary };
    sum.clamp(D3D12_MIP_LOD_BIAS_MIN, D3D12_MIP_LOD_BIAS_MAX)
}

/// The console's sampler description (27 words): flags, magnification,
/// minification, mip and depth filters, filter mode, three address modes,
/// minimum and maximum LOD, LOD bias, secondary bias, anisotropy, its bias
/// and threshold, comparison, border color, then tuning words.
pub(crate) fn console(words: &[u32; 27]) -> D3D12_SAMPLER_DESC {
    let f = |i: usize| f32::from_bits(words[i]);
    Fields {
        mag: words[1],
        min: words[2],
        mip: words[3],
        mode: words[5],
        address: [words[6], words[7], words[8]],
        min_lod: f(9),
        max_lod: f(10),
        bias: level_bias(f(11), upscaler_bias(f(12))),
        anisotropy: words[13],
        compare: words[16],
        border: [f(17), f(18), f(19), f(20)],
    }
    .host()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_level_biases_add() {
        let mut words = [0u32; 27];
        for (primary, secondary, expected) in
            [(0.0f32, -1.5f32, -1.5), (-0.25, -2.0, -2.25), (1.0, 3.0, 2.9375), (f32::NAN, -4.0, -2.0), (0.5, f32::INFINITY, 0.5)]
        {
            words[11] = primary.to_bits();
            words[12] = secondary.to_bits();
            assert_eq!(console(&words).MipLODBias, expected);
        }
    }

    #[test]
    fn soft_is_one_level_less_and_a_single_tap_is_a_point() {
        assert_eq!([0, 1, 2].map(|m| biased(-1.5, m)), [-1.5, -0.5, 0.0]);
        assert_eq!([0, 1, 2].map(|m| biased(-0.5, m)), [-0.5, 0.0, 0.0]);
        assert_eq!([0, 1, 2].map(|m| biased(1.0, m)), [1.0, 1.0, 0.0]);
        assert_eq!([Some("soft"), Some("0"), Some("sharp"), None].map(sharpness_asked), [1, 2, 0, 0]);
        let mut words = [0u32; 27];
        (words[1], words[2], words[3], words[13]) = (2, 2, 2, 1);
        assert_eq!(console(&words).Filter.0 & 0x54, 0);
        words[13] = 4;
        assert_eq!(console(&words).Filter.0 & 0x55, 0x55);
    }

    #[test]
    fn only_plain_anisotropic_samplers_are_raised() {
        assert_eq!(raised(0x55, 2, 16), 16);
        assert_eq!(raised(0x55, 8, 4), 8);
        assert_eq!(raised(0x55, 4, 0), 4);
        assert_eq!(raised(0xD5, 2, 16), 2);
        assert_eq!(raised(0x15, 1, 16), 1);
        assert_eq!(anisotropy_asked(Some("16x")), 16);
        assert_eq!(anisotropy_asked(Some("1")), 0);
        assert_eq!(anisotropy_asked(None), 0);
    }
}
