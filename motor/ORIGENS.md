# Origens do motor

O motor ROCKSTCHE parte do código público GPL-3.0-or-later `vodka-continued` 1.1.3 (https://git.gtahub.st/ClemEsBot1/vodka-continued, 27/12/2026), derivado do VIctory, e foi modificado pelo projeto ROCKSTCHE a partir de 28/12/2026. Continua sob a GPL-3.0-or-later (veja LICENSE).

Este arquivo guarda os avisos de autoria de cada parte, como estavam no código de origem.

## apps/rockstche/src/hooks.rs

- Ported from rockstchecity/rockstche#709 by deebsy, based on lobomfz/VIctory-xmem#466 by vMohammad24 (GPL-3.0-or-later).
- From Darner's vi_patch (crates/darner-loader/src/vi_patch.rs, GPL-3.0, TrustNo1, git.gtahub.st/trustno1/Darner, release v2026.12.04.01), one of ZiZc3's VI-Patch effects.

## apps/rockstche/src/hooks/stream_speed.rs

- Credit for the speed-limit idea goes to Jarvis-69 and the bogdy fork.

## apps/rockstche/src/record_room.rs

- When all are in use, its allocator (title+0x4f3fad0) looks once more under a lock, returns null and writes the record there: an access violation writing 0x10 at title+0x4f3fc13, on every thread that wants a record at that moment (skuza-oss/rockstche #3166, #3594).

## apps/rockstche/src/shader_manifest.rs

- Checked release manifest generation, adapted from ka1qux / Clancy.

## apps/rockstche/src/translate.rs

- Adapted from @fantastic-candy (#3028).

## apps/rockstche/src/translate/digests.rs

- The manifest framework is adapted from ka1qux / Clancy.

## apps/rockstche/src/translate/prepare.rs

- Adapted from hodenbaer (6d68f383, #1430).
- Adapted from hodenbaer #1201.

## crates/rockstche-formats/src/bcpack.rs

- BCPack texture decoding via Sergey Aksenov's fast-bcpack (rockstche#470).

## crates/rockstche-formats/src/bcpack/bcpack.rs

- See @wish131400's single-block streams (rockstchecity/rockstche#1855) and @SergeAx's fast-bcpack decoder (skuza-oss/rockstche#470).

## crates/rockstche-formats/src/bcpack/parity.rs

- Fixtures via Sergey Aksenov (@SergeAx), skuza-oss/rockstche#470, f408b7d.
- Synthetic streams from Darner's BCPack regressions (GPL-3.0-or-later, https://git.gtahub.st/TrustNo1/Darner, `docs/bcpack.md`), each with the length and FNV-1a hash of GDK `BCPackDecompress` output.

## crates/rockstche-formats/src/bcpack/tests.rs

- Synthetic streams and GDK BCPackDecompress results from @wish131400 (rockstchecity/rockstche#1855), via @SergeAx in skuza-oss/rockstche#470, GPL-3.0-or-later.
- https://github.com/SergeAx/rockstche/blob/f099b08011fc508d6c58969e36fb8616b28046ce/crates/rockstche-formats/src/bcpack.rs#L50-L62

## crates/rockstche-game/src/hooks.rs

- World scale identified by ToLIManl/VIctory-Hydra, Stage 14. sub rsp, 28h / vbroadcastss xmm0, [rip + disp32] (1.0).
- From Darner's vi_patch (crates/darner-loader/src/vi_patch.rs, GPL-3.0, TrustNo1, git.gtahub.st/trustno1/Darner, release v2026.12.04.01), one of ZiZc3's VI-Patch effects for the PS5 build (github.com/ZiZc3/VI-Patch), by way of VIda, per Darner's notes.

## crates/rockstche-game/src/prompts/font.rs

- Ported from Darner (tyr0nsur/Darner, crates/darner-game/src/prompts/font.rs, GPL-3.0-or-later).

## crates/rockstche-game/src/prompts/picture.rs

- The looks follow PengVIn's prompts (GPL-3.0-or-later).
- Original vector drawings by @xafters (PR #17).

## crates/rockstche-gpu/src/antilag.rs

- Ported from rockstchecity's `crates/rockstche-gpu/src/antilag.rs` (and in turn `eikkapine/jaxe` snapshot `amd` `09023980`, via RedHex `9ef8e0d3`).

## crates/rockstche-gpu/src/cardmem.rs

- Adapted from hodenbaer's ROCKSTCHE #1201 (1d8e69f1).

## crates/rockstche-gpu/src/dlss/nr.rs

- Sustained pressure takes cardmem 307 frames to call (former GitHub issue skuza-oss/rockstche#4053).

## crates/rockstche-gpu/src/dlssfg.rs

- Deferred retirement and capture epochs adapted from @fantastic-candy, #2918.
- Streamline wants the vectors normalised (a screen's width is 1): the upscaler's scale (to pixels of the vectors' texture) over that size, as Darner gives it.
- As Darner does: on, asked for 2 or more, yet showing one frame a present for SL_STUCK_AFTER presents in a row, it is switched off (on again at the next frame), at most SL_STUCK_TRIES times until it shows more again.

## crates/rockstche-gpu/src/hdr.rs

- Ported from Darner / bandaid (`hdr.rs`, GPL-3.0-or-later).
- `ROCKSTCHE_HDR_PAPER_WHITE`, else the `hdr_paper_white` setting, else `DARNER_HDR_PAPER_WHITE`, else 150.

## crates/rockstche-gpu/src/heapfeed.rs

- First fill adapted from ka1qux/clancy-rockstche 25f21397.

## crates/rockstche-gpu/src/heaps.rs

- Adapted from hodenbaer's ROCKSTCHE #1541.

## crates/rockstche-gpu/src/host.rs

- Adapted from dazacode's ROCKSTCHE #919 (RockstcheCity #1162, Kelvaroq 0091/0099).
- Adapted from hodenbaer (6d68f383, #1430).

## crates/rockstche-gpu/src/list.rs

- Based on mynzjerko's rockstche f93a07e9 via ByBogdy.

## crates/rockstche-gpu/src/mips/maintenance.rs

- HailLucifer666 #1678 and hodenbaer #1580: skip individual refusals, never the whole pass.

## crates/rockstche-gpu/src/nvprofile.rs

- Keep the test executable out of the driver's settings database (hodenbaer #1496, 15fe5a33).

## crates/rockstche-gpu/src/overlay/advisor.rs

- Adapted conceptually from TrustNo1/Darner at revision `04007a3`, `crates/darner-gpu/src/overlay/display.rs` (GPL-3.0-or-later): naming the frame's limiter from the GPU's busy share, the frame cap and memory pressure, with the setting that helps.

## crates/rockstche-gpu/src/pipeline/created.rs

- Adapted from hodenbaer #1521 (dd6bfd84), following HailLucifer666 #1090.

## crates/rockstche-gpu/src/pipeline/host.rs

- Adapted from hodenbaer #1498 (8ebc2323) and TokyoMkt #1043 via CGBJ/VIctory.
- 2026-12-26: prepare binding decisions with the final pipeline, following CoinTosser and contributors' Hustler (GPL-3.0-or-later), via Darner.
- https://git.gtahub.st/skodar/CoinTosser/src/commit/9defafee4e0b46765a5570410f801e10ba3e9fa3/crates/hustler-pc/src/render/plan.rs
- Shader hashes from `ROCKSTCHE_LEAN_SHADERS` (skuza-oss/rockstche#2171): a pipeline with any of them runs every stage unpromoted and unreplaced, like the sun-tile guard, on any GPU.
- hodenbaer's #1498 controls for TokyoMkt's #1043 (CGBJ/VIctory).

## crates/rockstche-gpu/src/pipeline/make.rs

- A failed compile also published a terminal result (hodenbaer #1201).
- Adapted from hodenbaer #1201.

## crates/rockstche-gpu/src/pipeline/manifest.rs

- Per-identity storage adapted from wh0am-i (skuza-oss/rockstche#1314).
- Scheduling and input switches do not change a PSO (hodenbaer #1201).

## crates/rockstche-gpu/src/poolheap.rs

- Adapted from ka1qux/clancy-rockstche adae0edb (GPL-3.0).

## crates/rockstche-gpu/src/primitive.rs

- Half-float conversion fixes and tests come from MrEikka/jaxe 735b23a27d (GPL-3.0-or-later), ported by @notgoodatstocks in #4879 on 2026-12-20 with an additional check for the NaN sign.

## crates/rockstche-gpu/src/residency.rs

- After Darner pull request 1180 by Baphomet (GPL-3.0-or-later).

## crates/rockstche-gpu/src/resource.rs

- Adapted from joshdude/PengVIn 9293224623de3e6800214d2cdaad20cc475cdb5d (GPL-3.0-or-later).
- MAX counts extend to the edge, even at a nonzero start (MrEikka, jaxe 7f9a303 via ByBogdy).

## crates/rockstche-gpu/src/resource/texture_at_cache.rs

- Bounded per-thread lookup adapted from Bud-Open (RockstcheCity #1279, 1b3a83d589b9) via ka1qux/clancy-rockstche 072268e50d1a.

## crates/rockstche-gpu/src/rr.rs

- Whether `ROCKSTCHE_RR_<name>` (or `DARNER_RR_<name>`) turns a part of the guides off: read once, as the environment is the launch's.

## crates/rockstche-gpu/src/rr/hit.rs

- Scene binding and copy based on @hodenbaer's #4029 (#4000).

## crates/rockstche-gpu/src/rt.rs

- Prebuilt compaction adapted from ka1qux's Clancy (0d66ded8f507).

## crates/rockstche-gpu/src/shader_cache.rs

- Manifest framework adapted from ka1qux / Clancy.
- Ported from Darner's `darner-gpu` `shader_cache` (GPL-3.0-or-later, release v2026.12.04.01).

## crates/rockstche-gpu/src/shadow.rs

- Shared hits adapted from Jardiim's ka1qux/clancy-rockstche b51bd24.

## crates/rockstche-gpu/src/shadow/objdirect.rs

- First use adapted from ka1qux/clancy-rockstche b7352bf0, retaining the cut and copy guards here.

## crates/rockstche-gpu/src/watch.rs

- Ported from the Darner fork (`DARNER_GUARD_HOT`, commit de5c6f678): a write fault that opens a block within that time of its guarding makes it rest that long unguarded.

## crates/rockstche-gpu/src/xefg.rs

- ROCKSTCHE ported XeSS frame generation on 2026-12-10 from MrEikka/jaxe (GPL-3.0, as rockstche), `crates/jaxe-gpu/src/xefg.rs`.

## crates/rockstche-hle/src/modules/dstorage.rs

- Synthetic GDK vectors from @wish131400 (rockstchecity/rockstche#1855) via @SergeAx (skuza-oss/rockstche#470, GPL-3.0-or-later).

## crates/rockstche-hle/src/modules/dstorage/store.rs

- Group adjacent records in writer scratch (@fantastic-candy, #2826).
- Adapted from @fantastic-candy (skuza-oss/rockstche#2181) for the batched writer.

## crates/rockstche-hle/src/modules/gameinput/haptics.rs

- Ported from lobomfz/VIctory-xmem#273 (`crates/victory-loader/src/haptics.rs`, f9b5585), Windows only.

## crates/rockstche-hle/src/modules/gameinput/menumouse.rs

- The mouse on the title's menus and map, ported from Darner's `gameinput.rs` (v2026.12.04.01): the system cursor shows and points.
- The physical poll can see a release before the window receives that message (#218, @hodenbaer in #1201).

## crates/rockstche-hle/src/modules/gameinput/mnk.rs

- Ported from Darner's `mnk.rs` (v2026.12.04.01): keys and mouse buttons press the pad's buttons, triggers and left stick as the file binds them; the mouse's motion is the right stick (the cursor kept at the window's centre and hidden while the game window has the focus); each wheel notch is a short press of `WheelUp` or `WheelDown`.

## crates/rockstche-hle/src/modules/gameinput/playstation.rs

- From lobomfz/VIctory-xmem#273 (`pad_effects.rs`).
- Targets: 0 and 1 the rumble motors (they reach the pad as rumble already), 2 L2, 3 R2, 4 the light bar (lobomfz/VIctory-xmem#273).

## crates/rockstche-hle/src/modules/placement.rs

- Adapted from ka1qux/clancy-rockstche 9be9ccf (GPL-3.0-or-later).

## crates/rockstche-hle/src/mouselook.rs

- Native 1:1 mouse aiming for retail b99f876b, ported from Darner's `mousehook.rs` (v2026.12.04.01;
- The mouse is captured (hidden, held in the client area, its counts taken) while the window has the focus, F10 is closed and the title is in the world and not on a pause, frontend, shop or modal screen (its globals, as Darner reads them).
- On the title's menus and map the cursor shows and points (Darner's map and fwui hooks, below; the input side is `gameinput::menumouse`): the menu item under it is selected, and the map's cursor follows it, a drag pans the map and the wheel zooms about it.
- Radians per mouse count at a zoom scale of 1 (Darner's default).
- ---- The map and the menus (Darner's map and fwui hooks) ----
- Darner's default 2.5, at which the map follows the cursor 1:1.

## crates/rockstche-hle/src/native_actions.rs

- Keeps our proven pad-emulation layer (`gameinput::mnk`), 1:1 `look_pull` mouse aiming (`mouselook`), Darner map/menu mouse, `VehicleAutoCenter`, and full Xbox/PS5 controller coexistence completely intact, while hooking the title's per-frame input update (`0x142232ff0`) for two targeted purposes:

## crates/rockstche-loader/src/callhook.rs

- Ported from Darner (darner-loader `callhook.rs`, v2026.12.04.01).

## crates/rockstche-loader/src/crash.rs

- Ported from `paales/Darner` (`94172d25ee`, trustno1-coder, GPL-3.0-or-later).
- Ported from `paales/Darner` (`973d06ffa8`, trustno1-coder, GPL-3.0-or-later).

## crates/rockstche-loader/src/parachute_guard.rs

- `paales/Darner` `e9f9f3601c`, trustno1-coder, GPL-3.0-or-later): reading an entry from a null script list returns `0` as the interpreter already does for an index past the list's end.

## crates/rockstche-loader/src/script_guard.rs

- The entity search answer is from the LinkoArts fork of rockstche, the interpreter's frame layout from clancy-rockstche by ka1qux (commits c1b11e4a1 and 14749f486, crates/clancy-loader/src/script_vm.rs and hooks.rs).

## crates/rockstche-loader/src/script_report.rs

- Starting a mission's minigame can end the title on every layer (skuza-oss/rockstche #289, #463, #763, #1406, #1640, #1969; rockstchecity/rockstche #2898 and others): access violation reading 0x2c at title+0x3de5030.

## crates/rockstche-shader/build.rs

- Shared manifest framework adapted from ka1qux / Clancy.

## crates/rockstche-shader/src/emit/bitcode/opt.rs

- Adapted from hodenbaer's ped_searches fixture in skuza-oss/rockstche#1489 (44b30536e3cb58bc90af7e2ae3f7816ff3a7c020).

## crates/rockstche-shader/src/emit/bitcode/opt/amd_branches.rs

- Adapted from hodenbaer's #1489 (44b30536).

## crates/rockstche-shader/src/emit/bitcode/opt/values.rs

- `CS_ScreenProbes_ActivateRays` (39f0e9aeb156a61c) needed more registers than there are, and AMD's compiler kept the rest in memory: 1.6 ms a frame became 133 on an RX 6600 XT (skuza-oss/rockstche #2073).

## crates/rockstche-shader/src/emit/by_hash.rs

- Ported from @challi1337's #3916, adapted from fablinoo/kelvaroq (GPL-3.0-or-later).

## crates/rockstche-shader/src/emit/by_hash/wide_tiles.rs

- Adapted verbatim from fablinoo/kelvaroq (Copyright (C) 2026 the Kelvaroq contributors, GPL-3.0-or-later), keyed by the title's own stored GFX10 code, which is the same here: the title's lighting-tile programs carry a tile's column in the low 8 bits of their coordinate word, whole to 255; a render of more than the title's 3840 columns overflows it at pixel 4096, and every lighting tile past the overflow loses the sun, the dark band at the right of a 5120x2160 frame.

## crates/rockstche-shader/src/emit/key.rs

- Manifest framework adapted from ka1qux / Clancy.

## crates/rockstche-shader/src/emit/lower.rs

- NVIDIA host float fast-path (ported from longroad 630bdb4 / VIctory-RTX 7ef45ba4): check only the non-constant factor when one factor is a finite non-zero normal constant; for two dynamic operands fall through to the 2-compare baseline instead of emitting FAbs + FAbs + FMin + OEQ (which bloats DXIL without helping).
- `ROCKSTCHE_BVH_FENCES`: the structure builder's atomics come after a device memory fence (port of VIctory-Belobug-AMD `72e748ea` / Darner `builder_fences`).
- Tells the translator that the host GPU is NVIDIA (enables opt-in bit-exact NVIDIA float forms ported from longroad 630bdb4 / VIctory-RTX 7ef45ba4 / foxhound).
- Native clamp for med3(x, lo_const, hi_const) (ported from longroad 630bdb4 / Darner).
- AMD BVH structure builder atomic ordering (VIctory-Belobug-AMD 72e748ea / Darner builder_fences): the leaf and node writes before an atomic are visible across thread groups.
- hodenbaer #1498 (8ebc2323).
- Adapted from hodenbaer's #1505 at bbc4959765855a2c1938f800e5d4c37eae6aa3af.

## crates/rockstche-shader/src/emit/lower/translation_tests.rs

- hodenbaer's cube-gradient regression from #1498 (8ebc2323).

## crates/rockstche-shader/src/emit/meshcounts.rs

- Regression coverage for hodenbaer's #1505 at bbc4959765855a2c1938f800e5d4c37eae6aa3af.

## crates/rockstche-shader/src/emit/mod.rs

- The PostFX effects [`with_postfx_strips`] leaves out, in the console code before anything reads it: every form and retry below starts from this program (as Darner's `translate_plain`).

## crates/rockstche-shader/src/emit/postfx.rs

- Ported from Darner (crates/darner-shader/src/emit/postfx.rs, GPL-3.0, TrustNo1, git.gtahub.st/trustno1/Darner, release v2026.12.04.01).
- Darner ported it from VIda (`victory-shader`'s `emit`), the vignette from a VIctory-MTrv0-Ultra build (2026-11-29), per Darner's notes, and the gradient after ZiZc3's VI-Patch "No Dark Edges".
- The matchers are Darner's, shape for shape and constant for constant; its whole-screen overlay strip is not ported. rockstche's own additions: a program a code rule by hash applies to ([`super::by_hash`]) is left as it is (the rule is keyed by the code as stored, which a strip would change), and the strips are put back when the translation unwinds.
- The PostFX composite's screen gradient (the dark screen edges, `ROCKSTCHE_DARK_EDGES=0`, the timecycle's `postfx_grad_*`: at night its top is multiplied by 0.1 and its bottom by 0.3, with a part the card works out from the picture; the "dark edges" VI-Patch takes away on the PS5).
- (Darner's test asks for its overlay strip here; it is not ported)

## crates/rockstche-shader/src/emit/shader/nonuniform.rs

- Adapted from ka1qux/clancy-rockstche d2050385 (CLANCY_HEAP_NONUNIFORM).

## crates/rockstche-shader/src/ir.rs

- Port of Darner water mosaic fix (`water_shading:CS_TransmissionVolumetrics_Tiled`): keep `s_cbranch_execz` skips whose skipped region contains a loop that never ends when EXEC is empty (otherwise the watchdog aborts the tile and leaves dark 8x8 mosaic slabs on the water surface, Issue #24).
- Adapted from hodenbaer's #1505 at bbc4959765855a2c1938f800e5d4c37eae6aa3af.

## crates/rockstche-shader/src/lib.rs

- Adapted from hodenbaer's #1505 (bbc4959765855a2c1938f800e5d4c37eae6aa3af).

## crates/rockstche-shader/src/structure.rs

- Adapted from hodenbaer's #1505 at bbc4959765855a2c1938f800e5d4c37eae6aa3af.

## crates/rockstche-shader/src/wide_tiles.rs

- Ported from @challi1337's #3916, adapted from fablinoo/kelvaroq (GPL-3.0-or-later).
- Representative flag combinations from kelvaroq, including each high bit individually and the required low bit.

## crates/rockstche-shader/translation_format.rs

- Translation manifest framework adapted from ka1qux / Clancy.

## crates/rockstche-ultrawide/src/patches.rs

- Full native output fits only when neither render nor UI pools need to grow (@hodenbaer #2451).

## shaders/replace/002e93a6cc2aa355.compute.hlsl

- Departure from the console code (by DexterZoo, JaxeMaster/Jaxe#364): the atlas the lighting reads gets lit_byte of the packed byte, and the history is read back through packed_byte: shadow_atlas_byte.hlsli says why.

## shaders/replace/07c93bfb77fecebb.compute.hlsl

- Departure from the console code (by DexterZoo, JaxeMaster/Jaxe#364): the atlas the lighting reads gets lit_byte of the packed byte, and the history is read back through packed_byte: shadow_atlas_byte.hlsli says why.

## shaders/replace/0e64f14fae060d04.compute.hlsl

- Departure from the console code (by DexterZoo, JaxeMaster/Jaxe#364): the atlas the lighting reads gets lit_byte of the packed byte, and the history is read back through packed_byte: shadow_atlas_byte.hlsli says why.

## shaders/replace/191ecaed66eea3b1.compute.hlsl

- Widened tile word (x on bits 0-8, y on 9-16, flags 1-15, bit 0 put back), adapted from kelvaroq (github.com/fablinoo/kelvaroq, GPL-3.0-or-later).

## shaders/replace/96ccb14ef981fd85.compute.hlsl

- Departure from the console code (by DexterZoo, JaxeMaster/Jaxe#364): the atlas the lighting reads gets lit_byte of the packed byte, and the history is read back through packed_byte: shadow_atlas_byte.hlsli says why.

## shaders/replace/b1eb5db361c10621.compute.hlsl

- Departure from the console code (by DexterZoo, JaxeMaster/Jaxe#364): the atlas the lighting reads gets lit_byte of the packed byte: shadow_atlas_byte.hlsli says why.

## shaders/replace/c07823591d4c66c0.compute.hlsl

- Departure from the console code (by DexterZoo, JaxeMaster/Jaxe#364): the atlas the lighting reads gets lit_byte of the packed byte: shadow_atlas_byte.hlsli says why.

## shaders/replace/dbdbf36298727135.compute.hlsl

- Departure from the console code (by DexterZoo, JaxeMaster/Jaxe#364): the atlas the lighting reads gets lit_byte of the packed byte, and the history is read back through packed_byte: shadow_atlas_byte.hlsli says why.

## shaders/replace/shadow_atlas_byte.hlsli

- By DexterZoo for Jaxe (JaxeMaster/Jaxe#364, GPL-3.0), with the packed byte in this layer's layout.

## shaders/smooth/191ecaed66eea3b1.compute.hlsl

- Widened tile word (x on bits 0-8, y on 9-16, flags 1-15, bit 0 put back), adapted from kelvaroq (github.com/fablinoo/kelvaroq, GPL-3.0-or-later).
