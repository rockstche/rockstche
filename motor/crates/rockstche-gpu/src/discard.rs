//! What the console's discard leaves in a colour target
//! (`ROCKSTCHE_DISCARD_CLEAR`: on; `0` off).
//!
//! The title takes a target of its alias pool into use with discard, straight
//! into a layout its shaders read (or read and write), and then reads texels
//! it has not written this frame. On the console the discard of a compressed
//! target leaves its metadata saying cleared, so those texels read as the
//! clear colour. The host's discard leaves the memory as it is: the last
//! frame's picture, or another member's where the pool's copies share memory.
//! So such a target is cleared on the host as the entry takes it into use.
//!
//! Which entries: out of the undefined layout, with the discard flag, into a
//! layout that is not written by draws, clears, copies or resolves alone, on a
//! direct list, of a colour target of one sample. Which targets: those of the
//! alias pool the title gave a clear value; where the pool's copies share
//! memory, those without one too (to zero). An entry whose texture the same
//! call names again, or that is one half of a split barrier, is left as it is.
//!
//! Adapted from another port of the same code, GPL-3.

use crate::barriers::{
    ACCESS_COMMON, ACCESS_NO_ACCESS, FULL, Global, LAYOUT_RENDER_TARGET, LAYOUT_UNDEFINED,
    LAYOUT_UNORDERED_ACCESS, SYNC_ALL, SYNC_NONE, Texture,
};
use windows::Win32::Graphics::Direct3D12::*;

pub(crate) const SYNC_RENDER_TARGET: u32 = 0x40;
pub(crate) const ACCESS_RENDER_TARGET: u32 = 0x8;
const SYNC_SPLIT: u32 = 0x8000_0000;
const DISCARD: u32 = 1;

/// What was written on the memory before the clear, whoever wrote it, is
/// done and flushed. (The undefined layout takes no access of its own.)
const DRAIN: Global = Global { sync: [SYNC_ALL, SYNC_RENDER_TARGET], access: [ACCESS_COMMON, ACCESS_COMMON] };

pub(crate) fn on() -> bool {
    static ON: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        // Off unless asked for: its picture and its cost are not settled.
        let on = std::env::var("ROCKSTCHE_DISCARD_CLEAR").as_deref().map(str::trim) == Ok("1");
        tracing::info!(on, "discarded targets read as cleared, as on the console (ROCKSTCHE_DISCARD_CLEAR)");
        on
    });
    *ON
}

/// How a target of the title's is cleared as a discard takes it into use
/// (`crate::resource::HostTexture::discard_clear`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Clear {
    format: u32,
    color: [f32; 4],
    dimension: i32,
    array: bool,
}

/// The [`Clear`] of a texture made as `desc`, `clear` being the title's clear
/// value (format, then the colour's four words), in the alias pool or not
/// (`in_pool`), whose copies share memory or not (`shares`).
pub(crate) fn clear_of(desc: &D3D12_RESOURCE_DESC, clear: Option<[u32; 5]>, in_pool: bool, shares: bool) -> Option<Clear> {
    if !in_pool
        || (clear.is_none() && !shares)
        || desc.SampleDesc.Count > 1
        || !desc.Flags.contains(D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET)
        || desc.Flags.contains(D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL)
        || desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER
    {
        return None;
    }
    let made = desc.Format.0 as u32;
    let format = if typeless(made) {
        // The view format the title names, else one of the family.
        clear.map(|c| c[0]).filter(|&f| f != 0 && !typeless(f) && family_of(f) == Some(made)).or_else(|| concrete(made))?
    } else {
        concrete(made)?
    };
    Some(Clear {
        format,
        color: clear.map_or([0.0; 4], |c| [1, 2, 3, 4].map(|i| f32::from_bits(c[i]))),
        dimension: desc.Dimension.0,
        array: desc.DepthOrArraySize > 1,
    })
}

const FAMILIES: [(u32, std::ops::RangeInclusive<u32>, u32); 12] = [
    // (typeless, its concrete colour formats, the one a clear takes)
    (1, 2..=4, 2),
    (9, 10..=14, 10),
    (15, 16..=18, 16),
    (23, 24..=25, 24),
    (27, 28..=32, 28),
    (33, 34..=38, 34),
    (39, 41..=43, 41),
    (48, 49..=52, 49),
    (53, 54..=59, 54),
    (60, 61..=64, 61),
    (90, 91..=91, 87),
    (92, 93..=93, 88),
];

fn typeless(format: u32) -> bool {
    matches!(format, 1 | 5 | 9 | 15 | 19 | 23 | 27 | 33 | 39 | 44 | 48 | 53 | 60 | 70 | 73 | 76 | 79 | 82 | 90 | 92 | 94 | 97)
}

/// The typeless format of colour format `format`.
fn family_of(format: u32) -> Option<u32> {
    match format {
        87 => Some(90),
        88 => Some(92),
        // D16 lies among the 16-bit formats and is no colour.
        55 => None,
        _ => FAMILIES.iter().find(|(_, of, _)| of.contains(&format)).map(|f| f.0),
    }
}

/// The format a clear's view of a target of `format` takes; none for one no
/// render target view has.
fn concrete(format: u32) -> Option<u32> {
    if typeless(format) {
        return FAMILIES.iter().find(|f| f.0 == format).map(|f| f.2);
    }
    let coloured = family_of(format).is_some() || matches!(format, 26 | 85 | 86 | 89 | 115);
    // (R9G9B9E5 and the signed-only formats are left to the host's own list:
    // the title makes no target of them.)
    coloured.then_some(format)
}

/// Whether an entry with `layout` (before, after), `sync` and `flags` takes a
/// target into use for reads of what it discards.
fn takes(layout: [u32; 2], sync: [u32; 2], flags: u32, written: bool) -> bool {
    layout[0] == LAYOUT_UNDEFINED
        && layout[1] != LAYOUT_UNDEFINED
        && flags & DISCARD != 0
        && !sync.contains(&SYNC_SPLIT)
        && (!written || matches!(layout[1], LAYOUT_UNORDERED_ACCESS | 20))
}

/// The entries of a call to clear: rewritten to end in the render target
/// layout, with the barriers that take each on to where the title's entry
/// goes in `then` (its place in `textures`, and the barrier), and what comes
/// before them drained in `kept`. `wants`: whether an entry's texture has a
/// [`Clear`]; `written`: whether the title writes in a layout.
pub(crate) fn plan(
    textures: &mut [Texture],
    kept: &mut Vec<Global>,
    then: &mut Vec<(usize, Texture)>,
    wants: impl Fn(usize) -> bool,
    written: impl Fn(u32) -> bool,
) {
    then.clear();
    for i in 0..textures.len() {
        let t = textures[i];
        if !takes(t.layout, t.sync, t.flags(), written(t.layout[1]))
            || !wants(i)
            || textures.iter().enumerate().any(|(j, o)| j != i && o.same_resource(&t))
        {
            continue;
        }
        let (sync, access) =
            if t.sync[1] == SYNC_NONE { (SYNC_ALL, ACCESS_COMMON) } else { (t.sync[1], t.access[1]) };
        then.push((
            i,
            t.moved([SYNC_RENDER_TARGET, sync], [ACCESS_RENDER_TARGET, access], [LAYOUT_RENDER_TARGET, t.layout[1]], 0),
        ));
        textures[i] = t.moved(
            [SYNC_ALL, SYNC_RENDER_TARGET],
            [ACCESS_NO_ACCESS, ACCESS_RENDER_TARGET],
            [LAYOUT_UNDEFINED, LAYOUT_RENDER_TARGET],
            t.flags(),
        );
    }
    if !then.is_empty() && !kept.contains(&FULL) && !kept.contains(&DRAIN) {
        kept.push(DRAIN);
    }
}

/// The mips and slices of a texture of `mips` and `slices` that a barrier's
/// range `sub` names in the first plane.
fn ranges(mips: u32, slices: u32, sub: [u32; 6]) -> (std::ops::Range<u32>, std::ops::Range<u32>) {
    if mips == 0 || slices == 0 {
        (0..0, 0..0)
    } else if sub[0] == u32::MAX {
        (0..mips, 0..slices)
    } else if sub[1] == 0 {
        if u64::from(sub[0]) >= u64::from(mips) * u64::from(slices) {
            return (0..0, 0..0);
        }
        let (mip, slice) = (sub[0] % mips, sub[0] / mips);
        (mip..mip + 1, slice..slice + 1)
    } else if sub[4] > 0 {
        (0..0, 0..0)
    } else {
        (sub[0]..sub[0].saturating_add(sub[1]).min(mips), sub[2]..sub[2].saturating_add(sub[3].max(1)).min(slices))
    }
}

// This thread's one render target view: a clear reads its view as it is
// recorded, so the slot is free again after each.
thread_local! {
    static VIEW: std::cell::RefCell<Option<ID3D12DescriptorHeap>> = const { std::cell::RefCell::new(None) };
}

/// Whether this thread has its view slot (made at the first ask): asked
/// before a plan is made, so that no texture is left without its clear.
pub(crate) fn ready() -> bool {
    VIEW.with_borrow_mut(|view| {
        if view.is_none() {
            let Some(host) = crate::host::host() else { return false };
            // SAFETY: a plain creation on our device.
            *view = unsafe {
                host.device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                    NumDescriptors: 1,
                    ..Default::default()
                })
            }
            .ok();
        }
        view.is_some()
    })
}

/// Records the clear of range `sub` of `texture`, in the render target
/// layout.
pub(crate) fn clear(list: &ID3D12GraphicsCommandList7, texture: &crate::resource::HostTexture, sub: [u32; 6]) {
    let (Some(how), Some(host)) = (texture.discard_clear(), crate::host::host()) else { return };
    let [mips, slices, _] = texture.shape();
    let (mips, slices) = ranges(mips, slices, sub);
    VIEW.with_borrow(|view| {
        let Some(heap) = view else { return };
        // SAFETY: a plain query of a live heap.
        let at = unsafe { heap.GetCPUDescriptorHandleForHeapStart() };
        for slice in slices {
            for mip in mips.clone() {
                let mut desc = D3D12_RENDER_TARGET_VIEW_DESC {
                    Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT(how.format as i32),
                    ..Default::default()
                };
                match (D3D12_RESOURCE_DIMENSION(how.dimension), how.array) {
                    (D3D12_RESOURCE_DIMENSION_TEXTURE3D, _) => {
                        desc.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE3D;
                        desc.Anonymous.Texture3D = D3D12_TEX3D_RTV { MipSlice: mip, FirstWSlice: 0, WSize: u32::MAX };
                    }
                    (D3D12_RESOURCE_DIMENSION_TEXTURE2D, true) => {
                        desc.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2DARRAY;
                        desc.Anonymous.Texture2DArray =
                            D3D12_TEX2D_ARRAY_RTV { MipSlice: mip, FirstArraySlice: slice, ArraySize: 1, PlaneSlice: 0 };
                    }
                    (D3D12_RESOURCE_DIMENSION_TEXTURE2D, false) => {
                        desc.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2D;
                        desc.Anonymous.Texture2D = D3D12_TEX2D_RTV { MipSlice: mip, PlaneSlice: 0 };
                    }
                    (_, true) => {
                        desc.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE1DARRAY;
                        desc.Anonymous.Texture1DArray =
                            D3D12_TEX1D_ARRAY_RTV { MipSlice: mip, FirstArraySlice: slice, ArraySize: 1 };
                    }
                    (_, false) => {
                        desc.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE1D;
                        desc.Anonymous.Texture1D = D3D12_TEX1D_RTV { MipSlice: mip };
                    }
                }
                // SAFETY: our slot, a live texture and a view of a
                // subresource it has; the list is open and holds the texture.
                unsafe {
                    host.device.CreateRenderTargetView(&texture.texture, Some(&desc), at);
                    list.ClearRenderTargetView(at, &how.color, None);
                }
            }
        }
    });
    said(texture, how);
}

/// Says the first targets cleared, and the count now and then.
fn said(texture: &crate::resource::HostTexture, how: Clear) {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static CLEARED: AtomicU64 = AtomicU64::new(0);
    static NAMED: std::sync::Mutex<Vec<(u64, u32, u32)>> = std::sync::Mutex::new(Vec::new());
    let cleared = CLEARED.fetch_add(1, Relaxed) + 1;
    if cleared > 4096 {
        if cleared.is_power_of_two() {
            tracing::info!(cleared, "discarded targets cleared so far");
        }
        return;
    }
    // SAFETY: a plain query on a live resource.
    let desc = unsafe { texture.texture.GetDesc() };
    let kind = (desc.Width, desc.Height, desc.Format.0 as u32);
    let mut named = NAMED.lock().unwrap_or_else(|e| e.into_inner());
    if named.len() < 24 && !named.contains(&kind) {
        named.push(kind);
        tracing::info!(
            width = desc.Width,
            height = desc.Height,
            format = desc.Format.0,
            color = ?how.color,
            "a discarded target the title's shaders read is cleared (said once a kind)"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_SAMPLE_DESC};

    fn target(format: i32) -> D3D12_RESOURCE_DESC {
        D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: 64,
            Height: 64,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT(format),
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
            ..Default::default()
        }
    }

    const BLACK: Option<[u32; 5]> = Some([10, 0, 0, 0, 0]);

    #[test]
    fn only_the_pools_colour_targets_are_cleared() {
        assert!(clear_of(&target(10), BLACK, true, false).is_some());
        assert_eq!(clear_of(&target(10), BLACK, false, false), None, "not of the pool");
        assert_eq!(clear_of(&target(10), None, true, false), None, "no clear value, memory of its own");
        assert_eq!(clear_of(&target(10), None, true, true).unwrap().color, [0.0; 4], "shared memory: zero");
        let mut depth = target(39);
        depth.Flags = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
        assert_eq!(clear_of(&depth, BLACK, true, true), None);
        let mut unordered = target(10);
        unordered.Flags = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
        assert_eq!(clear_of(&unordered, BLACK, true, true), None);
        let mut samples = target(10);
        samples.SampleDesc.Count = 4;
        assert_eq!(clear_of(&samples, BLACK, true, true), None);
    }

    #[test]
    fn a_typeless_target_takes_the_titles_format_or_its_familys() {
        let white = Some([31, 1f32.to_bits(), 1f32.to_bits(), 1f32.to_bits(), 1f32.to_bits()]);
        let how = clear_of(&target(27), white, true, false).unwrap();
        assert_eq!((how.format, how.color), (31, [1.0; 4]));
        // Another family's format is not one of the texture's views.
        assert_eq!(clear_of(&target(27), BLACK, true, false).unwrap().format, 28);
        assert_eq!(clear_of(&target(53), Some([55, 0, 0, 0, 0]), true, false).unwrap().format, 54, "D16 is no colour");
        assert_eq!(clear_of(&target(90), Some([87, 0, 0, 0, 0]), true, false).unwrap().format, 87);
        assert_eq!(clear_of(&target(70), BLACK, true, false), None, "block compressed");
    }

    fn entry(resource: usize, sync: [u32; 2], layout: [u32; 2], flags: u32) -> Texture {
        Texture::for_plan(resource, sync, layout, flags)
    }

    fn written(layout: u32) -> bool {
        matches!(layout, 2 | 3 | 4 | 8 | 10 | 20 | 23)
    }

    #[test]
    fn a_discard_into_a_read_goes_through_the_clear_and_ends_where_the_title_said() {
        let asked = entry(1, [SYNC_NONE, 0x10], [LAYOUT_UNDEFINED, 1], DISCARD);
        let (mut textures, mut kept, mut then) = (vec![asked], vec![], vec![]);
        plan(&mut textures, &mut kept, &mut then, |_| true, written);
        assert_eq!(kept, [DRAIN]);
        assert_eq!(textures[0].layout, [LAYOUT_UNDEFINED, LAYOUT_RENDER_TARGET]);
        assert_eq!(textures[0].access, [ACCESS_NO_ACCESS, ACCESS_RENDER_TARGET]);
        let [(0, back)] = then[..] else { panic!("one clear") };
        assert_eq!(back.layout, [LAYOUT_RENDER_TARGET, 1]);
        assert_eq!((back.sync[1], back.access[1]), (0x10, asked.access[1]));
        assert_eq!(back.flags(), 0, "the clear is not discarded");
    }

    #[test]
    fn an_entry_that_waits_for_nothing_after_it_still_orders_the_clear() {
        let (mut textures, mut kept, mut then) =
            (vec![entry(1, [SYNC_NONE, SYNC_NONE], [LAYOUT_UNDEFINED, 1], DISCARD)], vec![FULL], vec![]);
        plan(&mut textures, &mut kept, &mut then, |_| true, written);
        assert_eq!(kept, [FULL], "a full wait drains already");
        assert_eq!((then[0].1.sync[1], then[0].1.access[1]), (SYNC_ALL, ACCESS_COMMON));
    }

    #[test]
    fn other_entries_stand_as_the_title_stated_them() {
        let cases = [
            entry(1, [SYNC_NONE, 0x10], [LAYOUT_UNDEFINED, 1], 0),                      // no discard
            entry(1, [SYNC_NONE, 0x40], [LAYOUT_UNDEFINED, LAYOUT_RENDER_TARGET], DISCARD), // to be drawn
            entry(1, [0x10, 0x10], [3, 1], DISCARD),                                     // in use already
            entry(1, [SYNC_NONE, SYNC_SPLIT], [LAYOUT_UNDEFINED, 1], DISCARD),           // half a split
        ];
        for case in cases {
            let (mut textures, mut kept, mut then) = (vec![case], vec![], vec![]);
            plan(&mut textures, &mut kept, &mut then, |_| true, written);
            assert!(kept.is_empty() && then.is_empty());
            assert_eq!(textures[0].layout, case.layout);
        }
        // A texture the call names twice, and one with no clear.
        let twice = entry(1, [SYNC_NONE, 0x10], [LAYOUT_UNDEFINED, 1], DISCARD);
        for (mut textures, wants) in [(vec![twice, twice], true), (vec![twice], false)] {
            let (mut kept, mut then) = (vec![], vec![]);
            plan(&mut textures, &mut kept, &mut then, |_| wants, written);
            assert!(kept.is_empty() && then.is_empty());
        }
    }

    /// On the card, with the debug layer: a target the last use left red,
    /// taken into use again with discard straight into a read, reads as its
    /// clear colour, a whole typed one and a typeless array of two mips; and
    /// the layer has nothing to say.
    #[test]
    #[ignore = "requires hardware D3D12 with the debug layer and ROCKSTCHE_D3D12_DEBUG=1; run alone"]
    fn a_discarded_target_reads_as_its_clear_colour_on_the_card() {
        use windows::Win32::Graphics::Direct3D12::*;
        use windows::core::Interface;
        const SIZE: u32 = 256;
        let host = crate::host::host().expect("a D3D12 host");
        let device = host.device10().expect("ID3D12Device10");
        let info: ID3D12InfoQueue = host.device.cast().expect("run with ROCKSTCHE_D3D12_DEBUG=1");
        let blue = [0.0f32, 0.0, 1.0, 1.0].map(f32::to_bits);
        for (format, view, layers, mips) in [(28, 28, 1u16, 1u16), (27, 28, 2, 2)] {
            let mut desc = target(format);
            (desc.Width, desc.Height, desc.DepthOrArraySize, desc.MipLevels) = (u64::from(SIZE), SIZE, layers, mips);
            let value = [view, blue[0], blue[1], blue[2], blue[3]];
            let how = clear_of(&desc, Some(value), true, false).expect("a clear");
            // SAFETY: plain D3D12 calls on objects made here, waited for
            // before they end.
            unsafe {
                info.ClearStoredMessages();
                let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
                let desc1 = D3D12_RESOURCE_DESC1 {
                    Dimension: desc.Dimension,
                    Width: desc.Width,
                    Height: desc.Height,
                    DepthOrArraySize: desc.DepthOrArraySize,
                    MipLevels: desc.MipLevels,
                    Format: desc.Format,
                    SampleDesc: desc.SampleDesc,
                    Flags: desc.Flags,
                    ..Default::default()
                };
                let mut made: Option<ID3D12Resource> = None;
                device
                    .CreateCommittedResource3(
                        &heap,
                        D3D12_HEAP_FLAG_NONE,
                        &desc1,
                        D3D12_BARRIER_LAYOUT_UNDEFINED,
                        Some(std::ptr::from_ref(&value).cast()),
                        None::<&ID3D12ProtectedResourceSession>,
                        None,
                        &mut made,
                    )
                    .unwrap();
                let texture = made.unwrap();
                let subs = u32::from(layers) * u32::from(mips);
                let mut feet = vec![D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(); subs as usize];
                let mut total = 0;
                device.GetCopyableFootprints(&desc, 0, subs, 0, Some(feet.as_mut_ptr()), None, None, Some(&mut total));
                let back = host.read_back_buffer(crate::hostmem::Pool::Copies, total).unwrap();
                let queue: ID3D12CommandQueue = device
                    .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() })
                    .unwrap();
                let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
                let list: ID3D12GraphicsCommandList7 =
                    device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).unwrap();
                assert!(ready());
                // Red, left by an earlier use.
                let red = Clear { color: [1.0, 0.0, 0.0, 1.0], ..how };
                let held = crate::resource::HostTexture::for_discard_test(texture.clone(), Some(red));
                let drawn = Texture::discard_for_test(&texture, SYNC_RENDER_TARGET, ACCESS_RENDER_TARGET, LAYOUT_RENDER_TARGET);
                crate::barriers::record(&list, &[], &[drawn]);
                clear(&list, &held, drawn.sub);
                drop(held);
                // The title's entry: used as a render target, now read.
                let held = crate::resource::HostTexture::for_discard_test(texture.clone(), Some(how));
                let (mut textures, mut kept, mut then) =
                    (vec![Texture::discard_for_test(&texture, 0x200, 0x800, 7)], vec![], vec![]);
                plan(&mut textures, &mut kept, &mut then, |_| held.discard_clear().is_some(), written);
                assert_eq!(then.len(), 1);
                crate::barriers::record(&list, &kept, &textures);
                clear(&list, &held, then[0].1.sub);
                crate::barriers::record(&list, &[], &[then[0].1]);
                for (i, foot) in feet.iter().enumerate() {
                    let to = D3D12_TEXTURE_COPY_LOCATION {
                        pResource: std::mem::transmute_copy(&back),
                        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: *foot },
                    };
                    let from = D3D12_TEXTURE_COPY_LOCATION {
                        pResource: std::mem::transmute_copy(&texture),
                        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: i as u32 },
                    };
                    list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
                }
                list.Close().unwrap();
                queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
                let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
                queue.Signal(&fence, 1).unwrap();
                fence.SetEventOnCompletion(1, Default::default()).unwrap();
                let mut data = std::ptr::null_mut();
                back.Map(0, None, Some(&mut data)).unwrap();
                for (i, foot) in feet.iter().enumerate() {
                    let f = &foot.Footprint;
                    for (x, y) in [(0, 0), (f.Width / 2, f.Height / 2), (f.Width - 1, f.Height - 1)] {
                        let at = foot.Offset + u64::from(y * f.RowPitch + x * 4);
                        let texel = data.cast::<u8>().add(at as usize).cast::<[u8; 4]>().read_unaligned();
                        assert_eq!(texel, [0, 0, 255, 255], "format {format}, subresource {i}, {x} {y}");
                    }
                }
                let mut reds = 0;
                for i in 0..info.GetNumStoredMessages() {
                    let mut len = 0;
                    info.GetMessage(i, None, &mut len).unwrap();
                    let mut bytes = vec![0u64; len.div_ceil(8)];
                    let message = bytes.as_mut_ptr().cast::<D3D12_MESSAGE>();
                    info.GetMessage(i, Some(message), &mut len).unwrap();
                    let said = std::ffi::CStr::from_ptr((*message).pDescription.cast()).to_string_lossy();
                    // (The red one's: not the colour the target was made with.)
                    if (*message).ID == D3D12_MESSAGE_ID_CLEARRENDERTARGETVIEW_MISMATCHINGCLEARVALUE {
                        reds += 1;
                        continue;
                    }
                    assert!((*message).Severity.0 > 2, "the debug layer: {said}");
                }
                assert_eq!(reds, subs, "the title's own colour is the one the target was made with");
                device.GetDeviceRemovedReason().unwrap();
            }
        }
    }

    #[test]
    fn ranges_stay_inside_the_texture() {
        assert_eq!(ranges(4, 3, [u32::MAX, 0, 0, 0, 0, 0]), (0..4, 0..3));
        assert_eq!(ranges(4, 3, [9, 0, 0, 0, 0, 0]), (1..2, 2..3));
        assert_eq!(ranges(4, 3, [12, 0, 0, 0, 0, 0]), (0..0, 0..0));
        assert_eq!(ranges(4, 3, [1, u32::MAX, 1, 9, 0, 1]), (1..4, 1..3));
    }
}
