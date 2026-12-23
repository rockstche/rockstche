//! The upscaler on the card, over captured frames, against the trained model.

use std::path::PathBuf;

use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::Interface;

use super::*;

/// Name, size, format, bytes of a pixel: as the title gives them to FSR.
type Part = (&'static str, [u32; 2], DXGI_FORMAT, u32);

fn parts(render: [u32; 2], output: [u32; 2]) -> [Part; 4] {
    [
        ("colour", render, DXGI_FORMAT_R16G16B16A16_TYPELESS, 8),
        ("depth", render, DXGI_FORMAT_R32_TYPELESS, 4),
        ("vectors", render, DXGI_FORMAT_R16G16_FLOAT, 4),
        ("output", output, DXGI_FORMAT_R9G9B9E5_SHAREDEXP, 4),
    ]
}

/// A row in a buffer: to the 256 bytes of D3D12's copies.
fn pitch(part: &Part) -> u32 {
    (part.1[0] * part.3).next_multiple_of(256)
}

#[test]
fn quality_sizes_have_a_grid() {
    assert_eq!(cells([2560, 1440], [3840, 2160]), Some([1280, 720]));
    assert_eq!(cells([2288, 960], [3440, 1440]), Some([1148, 480]));
    assert_eq!(cells([1712, 960], [2560, 1440]), Some([856, 480]));
    assert_eq!(cells([1280, 720], [1920, 1080]), Some([640, 360]));
    assert_eq!(cells([1920, 1088], [3840, 2160]), None);
    assert_eq!(cells([3440, 1440], [3440, 1440]), None);
}

fn buffer(dev: &ID3D12Device, kind: D3D12_HEAP_TYPE, size: u64, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
    let mut made = None;
    // SAFETY: plain object creation.
    unsafe {
        dev.CreateCommittedResource(
            &D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() },
            D3D12_HEAP_FLAG_NONE,
            &D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: size,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                ..Default::default()
            },
            state,
            None,
            &mut made,
        )
    }
    .unwrap();
    made.unwrap()
}

fn texture(dev: &ID3D12Device, size: [u32; 2], format: DXGI_FORMAT, output: bool) -> ID3D12Resource {
    let mut made = None;
    // SAFETY: plain object creation.
    unsafe {
        dev.CreateCommittedResource(
            &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
            D3D12_HEAP_FLAG_NONE,
            &D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: u64::from(size[0]),
                Height: size[1],
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Flags: if output { D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS } else { D3D12_RESOURCE_FLAG_NONE },
                ..Default::default()
            },
            if output { D3D12_RESOURCE_STATE_UNORDERED_ACCESS } else { D3D12_RESOURCE_STATE_COPY_DEST },
            None,
            &mut made,
        )
    }
    .unwrap();
    made.unwrap()
}

/// Copies between a buffer of rows at [`pitch`] and a texture.
fn copy(list: &ID3D12GraphicsCommandList, texture: &ID3D12Resource, buffer: &ID3D12Resource, part: &Part, up: bool) {
    let (_, size, format, _) = *part;
    let mut image = D3D12_TEXTURE_COPY_LOCATION {
        pResource: ManuallyDrop::new(Some(texture.clone())),
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
    };
    let mut rows = D3D12_TEXTURE_COPY_LOCATION {
        pResource: ManuallyDrop::new(Some(buffer.clone())),
        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                Offset: 0,
                Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                    Format: format,
                    Width: size[0],
                    Height: size[1],
                    Depth: 1,
                    RowPitch: pitch(part),
                },
            },
        },
    };
    // SAFETY: live resources in the copy states, an open list; the clones are dropped once.
    unsafe {
        if up {
            list.CopyTextureRegion(&image, 0, 0, 0, &rows, None);
        } else {
            list.CopyTextureRegion(&rows, 0, 0, 0, &image, None);
        }
        ManuallyDrop::drop(&mut image.pResource);
        ManuallyDrop::drop(&mut rows.pResource);
    }
}

fn moved(list: &ID3D12GraphicsCommandList, texture: &ID3D12Resource, from: D3D12_RESOURCE_STATES, to: D3D12_RESOURCE_STATES) {
    let mut barrier = D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: ManuallyDrop::new(Some(texture.clone())),
                Subresource: 0,
                StateBefore: from,
                StateAfter: to,
            }),
        },
        ..Default::default()
    };
    // SAFETY: a live resource and an open list; the clone is dropped once.
    unsafe {
        list.ResourceBarrier(std::slice::from_ref(&barrier));
        let transition = &mut barrier.Anonymous.Transition;
        ManuallyDrop::drop(&mut transition.pResource);
    }
}

/// `ROCKSTCHE_CHIMASUP_FRAMES` is a folder with `frames.txt` (a line a frame:
/// name, jitter x, jitter y, scale x, scale y) and the captures' raw parts; the
/// weights go beside the test's executable. Writes `<name>-engine.raw` for the
/// comparison with the model, and prints the card's time. `ROCKSTCHE_CHIMASUP_SIZES`:
/// "render width, height, output width, height" (4K Quality without it).
#[test]
#[ignore = "requires hardware D3D12, ROCKSTCHE_CHIMAS_UPSCALER=1, weights and captured frames; run alone"]
fn captured_frames_on_the_card() {
    let dir = PathBuf::from(std::env::var("ROCKSTCHE_CHIMASUP_FRAMES").expect("the folder of frames"));
    let dev = &crate::host::host().expect("D3D12 host").device;
    let sizes: Vec<u32> = std::env::var("ROCKSTCHE_CHIMASUP_SIZES")
        .unwrap_or_else(|_| "2560 1440 3840 2160".to_owned())
        .split_whitespace()
        .map(|n| n.parse().unwrap())
        .collect();
    let (render, output) = ([sizes[0], sizes[1]], [sizes[2], sizes[3]]);
    let parts = parts(render, output);
    ask(true);
    let upscaler = Upscaler::default();
    // SAFETY: plain object creation; every list is waited for before its resources go.
    unsafe {
        let queue: ID3D12CommandQueue = dev
            .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() })
            .unwrap();
        let ticks_a_second = queue.GetTimestampFrequency().unwrap();
        let fence: ID3D12Fence = dev.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
        let mut queries: Option<ID3D12QueryHeap> = None;
        dev.CreateQueryHeap(
            &D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2, NodeMask: 0 },
            &mut queries,
        )
        .unwrap();
        let queries = queries.unwrap();
        let frames = std::fs::read_to_string(dir.join("frames.txt")).unwrap();
        for (n, line) in frames.lines().enumerate() {
            let words: Vec<&str> = line.split_whitespace().collect();
            let number = |i: usize| words[i].parse::<f32>().unwrap();
            let textures: [ID3D12Resource; 4] =
                std::array::from_fn(|i| texture(dev, parts[i].1, parts[i].2, i == 3));
            let list = crate::host::host().unwrap().new_list().unwrap();
            let mut uploads = Vec::new();
            for i in 0..3 {
                let bytes = std::fs::read(dir.join(format!("{}-{}.raw", words[0], parts[i].0))).unwrap();
                assert_eq!(bytes.len() as u32, pitch(&parts[i]) * parts[i].1[1], "{}", parts[i].0);
                let up = buffer(dev, D3D12_HEAP_TYPE_UPLOAD, bytes.len() as u64, D3D12_RESOURCE_STATE_GENERIC_READ);
                let mut at = std::ptr::null_mut();
                up.Map(0, None, Some(&mut at)).unwrap();
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), at.cast::<u8>(), bytes.len());
                up.Unmap(0, None);
                copy(&list.list, &textures[i], &up, &parts[i], true);
                moved(
                    &list.list,
                    &textures[i],
                    D3D12_RESOURCE_STATE_COPY_DEST,
                    D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                );
                uploads.push(up);
            }
            list.list.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 0);
            let ran = upscaler.dispatch(
                &list,
                [&textures[0], &textures[1], &textures[2], &textures[3]],
                Frame {
                    render,
                    output,
                    jitter: [number(1), number(2)],
                    vectors_scale: [number(3), number(4)],
                    vectors_at_output: false,
                    reset: n == 0,
                    depth_inverted: true,
                    sharpness: std::env::var("ROCKSTCHE_SHARPENING").ok().and_then(|s| s.parse().ok()).unwrap_or(0.0),
                },
            );
            assert!(ran, "the upscaler refused the frame: its warning says why");
            list.list.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 1);
            moved(
                &list.list,
                &textures[3],
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            );
            let size = u64::from(pitch(&parts[3]) * output[1]);
            let back = buffer(dev, D3D12_HEAP_TYPE_READBACK, size, D3D12_RESOURCE_STATE_COPY_DEST);
            let times = buffer(dev, D3D12_HEAP_TYPE_READBACK, 16, D3D12_RESOURCE_STATE_COPY_DEST);
            copy(&list.list, &textures[3], &back, &parts[3], false);
            list.list.ResolveQueryData(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &times, 0);
            list.list.Close().unwrap();
            queue.ExecuteCommandLists(&[Some(list.list.cast().unwrap())]);
            let value = n as u64 + 1;
            queue.Signal(&fence, value).unwrap();
            let event = CreateEventW(None, false, false, None).unwrap();
            fence.SetEventOnCompletion(value, event).unwrap();
            let waited = WaitForSingleObject(event, 60_000);
            CloseHandle(event).unwrap();
            assert_eq!(waited, WAIT_OBJECT_0);
            dev.GetDeviceRemovedReason().unwrap();
            let mut at = std::ptr::null_mut();
            back.Map(0, None, Some(&mut at)).unwrap();
            let out = std::slice::from_raw_parts(at.cast::<u8>(), size as usize);
            std::fs::write(dir.join(format!("{}-engine.raw", words[0])), out).unwrap();
            back.Unmap(0, None);
            times.Map(0, None, Some(&mut at)).unwrap();
            let t = std::slice::from_raw_parts(at.cast::<u64>(), 2);
            eprintln!("{}: {:.2} ms on the card", words[0], (t[1] - t[0]) as f64 * 1000.0 / ticks_a_second as f64);
            times.Unmap(0, None);
        }
    }
}
