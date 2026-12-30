//! The warm manifest: for each title pipeline made in an earlier run with the
//! same pipeline code, the name of its blob on disk (`super::blobs::name`), so that a
//! start after the first passes over a pipeline made only for its blob
//! (`super::make`, `Pending::make`) without translating its shaders or
//! describing its host pipeline (`HostPipeline::new`) to learn that name.
//!
//! Ported from RockstcheCity (`gamingwithhomie69/rockstchecity` `pipeline/manifest.rs`,
//! GPL-3.0-or-later) and adapted to ROCKSTCHE's shader-cache identity and runtime switches.
//! Adapted from another port of the same code, GPL-3 (see ORIGENS.md).
//!
//! A blob's name is a hash of the host description, which follows from the
//! title pipeline's key only for one state of everything between them: the
//! code that makes a name (translator, root signatures, the host's description
//! of the state; `build.rs`, [`PIPELINE_CODE`]), the translation's settings ([`translation_settings`]), the
//! screen effects left out (`crate::shader_cache::postfx_asked`), the
//! shader replacements, the static samplers' places (`super::samplers`), the
//! host's D3D12 runtime and the environment's switches. The file holds a hash
//! of all of them ([`Parts`]); each identity has its own file and its header
//! must still match. A name with this run's own sampler places is never
//! kept ([`note`]). A pipeline passed over by the manifest still has its blob
//! checked on disk (`super::blobs::on_disk`), so a missing or deleted blob is
//! made as before.
//!
//! An update that leaves that code alone keeps the manifest. What the list of
//! sources in `build.rs` misses is caught by a [`Trial`]: every run describes a
//! few hundred of the listed pipelines after all and drops the whole manifest
//! if their names are others. A wrong entry costs a warm-up, never a picture:
//! only pipelines made for their blob alone are passed over, and one that a
//! draw asks for is always described.
//!
//! Each `warm-manifest-v2-<identity>.bin` beside the blobs holds [`MAGIC`], the
//! identity (32 bytes), then records in strictly increasing key order. Each
//! record pairs a 16-byte title pipeline key with a 16-byte blob name. The
//! final 32 bytes are the BLAKE3 digest of the header and all records. A
//! damaged manifest is discarded in full because even an incorrect name can
//! refer to a usable blob for a different pipeline. When entries change,
//! `super::blobs::save_created` publishes the whole file by atomic rename.
//!
//! `ROCKSTCHE_WARM_MANIFEST` (read as `rockstche_core::switch::word_in` reads a word):
//! unset, empty, `1`, `on`, `true` or `yes` on; `0`, `off`, `false` or `no`
//! off; `verify` makes each pipeline the manifest would pass over anyway and
//! warns of an entry whose name differs. Any other value warns and is on.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, Once, OnceLock};

use rockstche_shader::emit::Strips;

const FILE_PREFIX: &str = "warm-manifest-v2-";
/// Keep a few configurations across upgrades without accumulating a file per executable forever.
const KEEP_MANIFESTS: usize = 8;
const MAGIC: &[u8; 8] = b"VICMAN02";
/// The first of the identity's parts: a change of the format or of what a
/// name follows from changes it.
const VERSION: &[u8] = b"warm-manifest-v2";
const IDENTITY: usize = 32;
const HEADER: usize = MAGIC.len() + IDENTITY;
const RECORD: usize = 32;
/// The digest of the sources a blob's name follows from (`build.rs`).
const PIPELINE_CODE: &str = env!("ROCKSTCHE_PIPELINE_CODE");

/// Variables of these names change nothing a blob's name follows from:
/// runtime knobs, logging, UI/presentation toggles, stall and crash
/// diagnostics, and this switch itself.
const RUNTIME_ONLY: &[&str] = &[
    "ROCKSTCHE_MESH_DRAIN",
    "ROCKSTCHE_QUEUE_COALESCE",
    "ROCKSTCHE_CACHE_GC",
    "ROCKSTCHE_CACHE_GC_GRACE_DAYS",
    // The view-age switch (`texevents`): whether a streamed texture's view
    // is made ahead and its slot held, or the young ones only counted. It
    // is read at record time and reaches no pipeline's description, so an
    // A/B of it keeps the manifest.
    "ROCKSTCHE_VIEW_AGE",
    // These waits affect command recording only, never the pipeline description.
    "ROCKSTCHE_RTAS_COPY_BARRIER",
    // Profile storage is independent of pipeline descriptions. The actual
    // post-processing settings are hashed separately in identity_now.
    "ROCKSTCHE_DATA_DIR",
    "ROCKSTCHE_LOADED_DETILE",
    "ROCKSTCHE_SDL",
    "ROCKSTCHE_UPLOAD_ARENA_SHARED",
    "ROCKSTCHE_UPLOAD_ARENA_AHEAD",
    "ROCKSTCHE_HEAP_GROW_ONE",
    "ROCKSTCHE_UPLOAD_HEAP_RETAIN",
    "ROCKSTCHE_HOST_RAM_FLOOR_MB",
    "ROCKSTCHE_ASYNC_RESIDENT",
    "ROCKSTCHE_MIPS_READ_POOL",
    "ROCKSTCHE_TEXEVENTS_DEFER_BLOCKED",
    "ROCKSTCHE_TEXEVENTS_WAIT_LOG",
    "ROCKSTCHE_ADAPTIVE_MIP_LIMITS",
    "ROCKSTCHE_TEXTURE_ALLOC_INFO_CACHE",
    "ROCKSTCHE_TEXTURE_AT_CACHE",
    "ROCKSTCHE_TEXHEAP_FAST_SEARCH",
    "ROCKSTCHE_CARD_HEAP_MB",
    "ROCKSTCHE_GEOMETRY_CHUNK_MB",
    "ROCKSTCHE_GEOMETRY_FULLEST_FIRST",
    "ROCKSTCHE_FED_DIRECT",
    "ROCKSTCHE_RT_TRANSIENT_POOL",
    "ROCKSTCHE_RT_COMPACT_SEGREGATE",
    "ROCKSTCHE_GUARD_RT_DISPATCH",
    "ROCKSTCHE_RT_FULL_TLAS",
    "ROCKSTCHE_RT_SCOPED_BARRIERS",
    "ROCKSTCHE_RT_PREBUILD_MEMO",
    // Structure build diagnostics and ordering (#1568, #4910).
    "ROCKSTCHE_RT_SERIAL_BUILDS", "ROCKSTCHE_RT_BUILD_LOG",
    "ROCKSTCHE_RT_ORDER_POSITION_COPIES", "ROCKSTCHE_RT_MAX_BATCH", "ROCKSTCHE_RT_STAGE_POST_BUILD",
    "ROCKSTCHE_INDIRECT_ADAPTIVE_SPLIT",
    "ROCKSTCHE_CLAMP_HOIST",
    "ROCKSTCHE_BIND_UNIFIED",
    "ROCKSTCHE_INLINE_COMPUTE_V2", "ROCKSTCHE_INLINE_GRAPHICS_BIND",
    "ROCKSTCHE_TEXTURE_ASYNC_UPLOAD",
    "ROCKSTCHE_CARD_PRELUDE",
    "ROCKSTCHE_SAFECOPY_SSE2_CUTOFF",
    "ROCKSTCHE_SAFECOPY_COMPACT",
    // Whether the title's cache write-back loop runs after its range is
    // heard (`apps/rockstche` `heap_events`): no byte of any buffer follows.
    "ROCKSTCHE_SKIP_TITLE_CLWB",
    // Which thread holds which lock while a close's bytes are copied, and
    // whether a close with the bytes its copy holds goes up again
    // (`crate::shadow`): the same bytes on the card either way.
    "ROCKSTCHE_UNLOCK_COPY_OFFLOCK",
    "ROCKSTCHE_UNLOCK_SKIP_UNCHANGED",
    // How a piece's system copy is read on its way up (`crate::pieces`).
    "ROCKSTCHE_PIECES_READ_IN_PLACE",
    "ROCKSTCHE_DESCRIPTOR_SINGLE_PASS",
    "ROCKSTCHE_DESC_READ_YIELD",
    "ROCKSTCHE_DESCRIPTOR_COARSE_STRIPES",
    "ROCKSTCHE_DSTORAGE_STARVATION_GUARD",
    "ROCKSTCHE_DSTORAGE_ZLIB_ROTATE",
    "ROCKSTCHE_FRAME_BATCH_POOL",
    "ROCKSTCHE_FRAME_BATCH_RECOVERY",
    "ROCKSTCHE_OPUS_AVX2_SILK",
    "ROCKSTCHE_HOT_FLAGS_CACHE",
    "ROCKSTCHE_THIN_BOOST_CAP_STREAMING",
    "ROCKSTCHE_THIN_STEAL_SMALLEST",
    "ROCKSTCHE_THIN_PREFIX_FLUSH",
    // Who translates lists when, never what is translated.
    "ROCKSTCHE_THIN_PRIORITY_HOLD",
    "ROCKSTCHE_THIN_TAIL_BOOST",
    "ROCKSTCHE_THIN_SPIN_US",
    "ROCKSTCHE_THIN_BACKGROUND_MAX",
    "ROCKSTCHE_THIN_BACKGROUND_PHASE",
    "ROCKSTCHE_STREAM_SCORE",
    "ROCKSTCHE_DSTORAGE_SHIELD",
    "ROCKSTCHE_STREAM_SPEED_RULE",
    "ROCKSTCHE_THIN_ADAPTIVE_SHED",
    "ROCKSTCHE_THIN_EARLY_LARGE",
    "ROCKSTCHE_STAGE_QUICK_META",
    "ROCKSTCHE_COPY_SIMPLE_FAST_WRITE",
    "ROCKSTCHE_COMPACT_TRANSIENT_CACHE",
    "ROCKSTCHE_SWAP_BUFFERS",
    "ROCKSTCHE_BUFFER_SEQ_ISOLATE",
    "ROCKSTCHE_POOL_PACK",
    "ROCKSTCHE_UHD_PACK",
    "ROCKSTCHE_PLACED_UNMAP_EVICT",
    "ROCKSTCHE_RESIDENCY_ALIAS_POOL",
    "ROCKSTCHE_RESIDENCY_TITLE_HEAP",
    "ROCKSTCHE_RESIDENCY_IDLE_LOW",
    "ROCKSTCHE_RR_MENU_PLAIN",
    "ROCKSTCHE_PLACED_DROP_EVICT",
    "ROCKSTCHE_EVIDENCE_TELEMETRY",
    "ROCKSTCHE_EVIDENCE_INVENTORY",
    "ROCKSTCHE_EVIDENCE_TEST_SOURCE_FALLBACK",
    "ROCKSTCHE_TEX_BLOCK_MB",
    "ROCKSTCHE_RECORD_PRIORITY",
    "ROCKSTCHE_PRIORITY_BOOST",
    "ROCKSTCHE_TITLE_PRIORITY_MAX",
    "ROCKSTCHE_CORES",
    "ROCKSTCHE_AUDIO_CORES",
    "ROCKSTCHE_AUDIO_LOGICAL_CAP",
    "ROCKSTCHE_AUDIO_BUFFER_MS",
    "ROCKSTCHE_AUDIO_MMCSS",
    "ROCKSTCHE_AUDIO_TIMING",
    "ROCKSTCHE_MIXER_CADENCE",
    "ROCKSTCHE_THIN_PRIORITY",
    "ROCKSTCHE_THIN_CORES",
    "ROCKSTCHE_THIN_THREADS",
    "ROCKSTCHE_THIN_CAP_16T",
    "ROCKSTCHE_THIN_EARLY_PRIORITY",
    "ROCKSTCHE_THIN_LARGEST_FIRST",
    "ROCKSTCHE_THIN_STREAM_YIELD",
    "ROCKSTCHE_SL_REFLEX_LIMIT",
    "ROCKSTCHE_SL_REFLEX_MARKERS_OPT",
    "ROCKSTCHE_SL_REFLEX_SLEEP",
    "ROCKSTCHE_D3D12_BG_MODE",
    // Changes barriers and markers in lists, no pipeline. The launcher sets
    // it for a few runs after a graphics failure.
    "ROCKSTCHE_D3D12_DRED",
    "ROCKSTCHE_REFLEX_WITH_XEFG",
    "ROCKSTCHE_REFLEX_CPU_SLEEP",
    "ROCKSTCHE_THIN_TRACE_MS",
    "ROCKSTCHE_PSO_BIND_TRACE_US",
    "ROCKSTCHE_PSO_PREBIND",
    "ROCKSTCHE_PSO_ACTIVITY",
    "ROCKSTCHE_BG_ECORES",
    "ROCKSTCHE_PIPELINE_BANNER",
    // Adapted from another port of the same code, GPL-3 (see ORIGENS.md).
    "ROCKSTCHE_PIPELINE_WORKERS",
    "ROCKSTCHE_PIPELINE_RECOVERY",
    // How a submission is split for the queue (`host::sendprep`).
    "ROCKSTCHE_SEND_AS_PREPARED",
    "ROCKSTCHE_SEND_AS_PREPARED_PARTS",
    "ROCKSTCHE_SEND_AS_PREPARED_MIN_WEIGHT",
    "ROCKSTCHE_SEND_AS_PREPARED_MAX_INFLIGHT",
    "ROCKSTCHE_DEFER_CLOSE",
    "ROCKSTCHE_BATCH_DETILE",
    "ROCKSTCHE_SYNC_LOG",
    "ROCKSTCHE_NV_COMPILER_PRIO",
    "ROCKSTCHE_DRIVER_CORES",
    "ROCKSTCHE_THROTTLE_NV_COMPILER",
    "ROCKSTCHE_LAZY_PIPELINES",
    "ROCKSTCHE_LAZY_DRAWN_REPLAY",
    "ROCKSTCHE_CUT_PSO_PRELOAD",
    "ROCKSTCHE_WARM_SIBLINGS",
    "ROCKSTCHE_IN_WORLD_PIPELINE_WORKERS",
    "ROCKSTCHE_HITCH_MS",
    // Which views of a table a draw makes with an end (`host` `hit_record_ends`): no shader or PSO.
    "ROCKSTCHE_HIT_RECORD_ENDS",
    // When freed textures, copies, RT structures and piece ranges are
    // released, nothing of a pipeline.
    "ROCKSTCHE_HOLD_FREED",
    "ROCKSTCHE_SNAPSHOT_WIPE",
    "ROCKSTCHE_SNAPSHOT_SCATTER",
    "ROCKSTCHE_RR_PREWARM_SR",
    "ROCKSTCHE_RR_FRESH_FRAMES",
    // The raw forms are pipelines of their own, made beside the title's.
    "ROCKSTCHE_RR_RAW",
    "ROCKSTCHE_RR_IN_ORDER",
    // Read by diagnostics builds only: values of the raw passes, no pipeline of the title's.
    "ROCKSTCHE_RR_RAW_KEEP", "ROCKSTCHE_RR_RAW_SPECMV", "ROCKSTCHE_RR_RAW_WORDS", "ROCKSTCHE_RR_RAW_FAULT",
    "ROCKSTCHE_PREPARE_FORCE_PIPELINES",
    "ROCKSTCHE_PRELOAD",
    "ROCKSTCHE_KEEP_GRAPHICS_PIPELINES",
    "ROCKSTCHE_DRIVER_CACHE_TRIM", "ROCKSTCHE_DRIVER_CACHE_WARM", "ROCKSTCHE_KEEP_MIN_FREE_MB",
    "ROCKSTCHE_TILES_AFTER_COPIES", "ROCKSTCHE_COMPILER_GUARD",
    // Resource placement and which thread records the same command lists.
    "ROCKSTCHE_PLACE_MOVE", "ROCKSTCHE_COPY_ADMIT_RESERVE_MB", "ROCKSTCHE_COPY_SLAB_BUDGET", "ROCKSTCHE_COPY_SLAB_BINS", "ROCKSTCHE_COPY_SLAB_REUSE",
    "ROCKSTCHE_BIND_SPARE_TRIM", "ROCKSTCHE_IDLE_INDIRECT_CAP_MB",
    "ROCKSTCHE_ASYNC_CLOSE", "ROCKSTCHE_CBV_SCRATCH_REUSE", "ROCKSTCHE_SECONDARY_MIP_BIAS",
    // Changes pipelines, but so does the settings file: `Parts::aniso16` has the outcome.
    "ROCKSTCHE_ANISO_16",
    // Three switches in a table of the title's (`apps/rockstche`, `gi_ultra`); no shader changes.
    "ROCKSTCHE_FULL_REFLECTIONS",
    "ROCKSTCHE_SHADOW_SLABS", "ROCKSTCHE_COPY_SLAB", "ROCKSTCHE_DEFER_LISTS", "ROCKSTCHE_ALLOCATOR_RESETS",
    // How many host lists take the same title recordings, in the same order.
    "ROCKSTCHE_CARRIERS", "ROCKSTCHE_CARRIER_SMALL_WORDS", "ROCKSTCHE_CARRIER_MAX_WORDS", "ROCKSTCHE_CARRIER_MAX_SEGMENTS",
    "ROCKSTCHE_CARRIER_RUN_WORDS",
    "ROCKSTCHE_KEEP_DRAWN_PIPELINES",
    "ROCKSTCHE_KEEP_WORLD_LOAD",
    "ROCKSTCHE_KEPT_MIPS_MB",
    "ROCKSTCHE_KEPT_HOLES_CREDIT",
    "ROCKSTCHE_QUAD_PREWARM",
    "ROCKSTCHE_QUAD_VARIANT_WAIT",
    "ROCKSTCHE_PIPELINE_WAIT_MS",
    "ROCKSTCHE_PIPELINE_HOLD_PRIORITY",
    "ROCKSTCHE_PIPELINE_BLOBS_MEMORY_MB",
    "ROCKSTCHE_WORKER_STACK_MB",
    "ROCKSTCHE_LOG",
    "ROCKSTCHE_LOG_FILE",
    "ROCKSTCHE_CARD_TIMES",
    "ROCKSTCHE_CARD_WAIT",
    "ROCKSTCHE_CARD_WAIT_BOUND_S",
    // Private recording paths, sample position and pacing have no effect
    // on translated title shaders or the pipeline descriptions they use.
    "ROCKSTCHE_CAPTURE",
    "ROCKSTCHE_CAPTURE_FULLRES",
    "ROCKSTCHE_CAPTURE_WORLD",
    "ROCKSTCHE_CAPTURE_WORLD_EVERY",
    "ROCKSTCHE_CAPTURE_FRAMES",
    "ROCKSTCHE_REPLAY_CAPTURE",
    "ROCKSTCHE_REPLAY_AFTER",
    "ROCKSTCHE_REPLAY_LIVE",
    "ROCKSTCHE_REPLAY_UNPACED",
    "ROCKSTCHE_TABLE_REPLAY_CAPTURE",
    "ROCKSTCHE_TABLE_REPLAY_AFTER",
    "ROCKSTCHE_TRACY_FINE",
    "ROCKSTCHE_TRACY_WAIT",
    "ROCKSTCHE_WARM_MANIFEST",
    "ROCKSTCHE_STALL_S",
    "ROCKSTCHE_STACKS",
    "ROCKSTCHE_STACKS_AT_KILL",
    "ROCKSTCHE_TITLE_WATCHDOG",
    "ROCKSTCHE_SUBMIT_AHEAD",
    // Which thread waits for a submission's lists.
    "ROCKSTCHE_SUBMIT_AHEAD_TRANSLATE",
    "ROCKSTCHE_HIDE_PIPELINE_BANNER",
    "ROCKSTCHE_GAME_LANGUAGE",
    "ROCKSTCHE_WEATHER",
    "ROCKSTCHE_WEATHER_FIX",
    "ROCKSTCHE_RAIN_FIX",
    // A CPU patch of the title's letterbox height: no shader or pipeline changes.
    "ROCKSTCHE_NO_LETTERBOX",
    // Where the host keeps its buffers: no shader or pipeline changes.
    "ROCKSTCHE_RESIZABLE_BAR",
    "ROCKSTCHE_VSYNC",
    "ROCKSTCHE_SL_PRELOAD",
    "ROCKSTCHE_SWAPCHAIN_BUFFERS",
    "ROCKSTCHE_NO_TEARING",
    "ROCKSTCHE_PERF_OVERLAY",
    "ROCKSTCHE_PANEL_SCALE",
    "ROCKSTCHE_PANEL_POSITION",
    "ROCKSTCHE_MENU_SCALE",
    "ROCKSTCHE_OVERLAY_OPACITY",
    "ROCKSTCHE_PANEL_KEY",
    "ROCKSTCHE_HDR_PAPER_WHITE",
    "ROCKSTCHE_HDR_MAX_NITS",
    "ROCKSTCHE_HDR_REFRESH",
    "ROCKSTCHE_COLOR_FILTER",
    "ROCKSTCHE_OVERLAY_THEME",
    "ROCKSTCHE_SHARPENING",
    "ROCKSTCHE_SHARPENER",
    "ROCKSTCHE_SHARPEN_RCAS_TILE",
    "ROCKSTCHE_DLSS_PRESET",
    "ROCKSTCHE_DLSS_JITTER_32",
    "ROCKSTCHE_RR_PRESET",
    "ROCKSTCHE_XESS_FG",
    // The hosted ultrawide UI plane only changes the title's buffer layout.
    "ROCKSTCHE_UW_MAP",
    "ROCKSTCHE_4K_UI_PLANE",
    // Frame pacing and memory reporting do not change pipeline descriptions.
    "ROCKSTCHE_FRAME_RATE",
    "ROCKSTCHE_FRAME_PACING",
    "ROCKSTCHE_FRAME_WAITABLE_TIMER", "ROCKSTCHE_PRESENT_GATE",
    "ROCKSTCHE_FRAME_FLIP_CAP_ONLY",
    "ROCKSTCHE_FRAME_CATCH_UP",
    "ROCKSTCHE_FLIP_REBASE",
    "ROCKSTCHE_PRESENT_MAX_INFLIGHT",
    // Anti-Lag 2 only paces presents; it reaches no pipeline description.
    "ROCKSTCHE_ANTI_LAG",
    "ROCKSTCHE_MEM_LOG",
    "ROCKSTCHE_INSTANCE_LIST_GUARD",
    "ROCKSTCHE_WINDOW_FENCE",
    "ROCKSTCHE_RECORD_POOL",
    "ROCKSTCHE_NR_DIRECT_LEGACY",
    // Audio decoding and pad effects (`rockstche-hle`): read by the sound and pad
    // threads only.
    "ROCKSTCHE_AUDIO_ASYNC",
    "ROCKSTCHE_STEREO_AUDIO",
    "ROCKSTCHE_SPATIAL_FRAMES",
    "ROCKSTCHE_SPATIAL_LATENCY_MS",
    "ROCKSTCHE_SPATIAL_BASS_DB",
    "ROCKSTCHE_SPATIAL_BASS_HZ",
    "ROCKSTCHE_SPATIAL_LFE_DB",
    "ROCKSTCHE_SPATIAL_GAIN_DB",
    "ROCKSTCHE_SPATIAL_LOG",
    "ROCKSTCHE_AUDIO_PRIORITY",
    "ROCKSTCHE_XMA_HOLD_MS",
    "ROCKSTCHE_XMA_REFILL",
    "ROCKSTCHE_OPUS",
    "ROCKSTCHE_HAPTICS_GAIN_DB",
    "ROCKSTCHE_HAPTICS_LOG",
    "ROCKSTCHE_PAD_EFFECTS_LOG",
    "ROCKSTCHE_SDL_PATH",
    // Input and prompts. Keep these exact so an unrelated new switch
    // still participates in the identity by default.
    "ROCKSTCHE_HIDE_PAD_CURSOR",
    "ROCKSTCHE_MOUSE_RAW_BATCH",
    "ROCKSTCHE_MOUSE_RAW_THREAD",
    "ROCKSTCHE_INPUT_SCRIPT",
    "ROCKSTCHE_CONTROLS",
    "ROCKSTCHE_PROMPTS",
    // The controller's sound, haptics and connection, and which prompt icons
    // follow it: none of them reaches a pipeline.
    "ROCKSTCHE_PROMPTS_LIVE_SYMBOLS",
    "ROCKSTCHE_DS_SPEAKER",
    "ROCKSTCHE_DS_SPEAKER_GAIN_DB",
    "ROCKSTCHE_DS_BT_HAPTICS",
    "ROCKSTCHE_DS_BT_BUFFER",
    "ROCKSTCHE_DS_LINK",
    "ROCKSTCHE_DS_GAME_AUDIO",
    "ROCKSTCHE_MNK_BINDINGS",
    "ROCKSTCHE_DS_TRIGGERS",
    "ROCKSTCHE_DS_TRIGGER_STRENGTH",
    "ROCKSTCHE_DS_TRIGGER_RUMBLE",
    "ROCKSTCHE_DS_HAPTICS",
    "ROCKSTCHE_DS_LIGHTBAR",
    "ROCKSTCHE_DS_TOUCHPAD",
    "ROCKSTCHE_DS_SDL",
    "ROCKSTCHE_DUALSENSE",
    // Store entitlements, the DirectStorage cap and queue/thread layout.
    "ROCKSTCHE_OWNED",
    "ROCKSTCHE_DSTORAGE_CACHE_GB",
    "ROCKSTCHE_DSTORAGE_PRIORITY",
    "ROCKSTCHE_DSTORAGE_WORKERS",
    "ROCKSTCHE_DSTORAGE_BARRIER_PRIO",
    "ROCKSTCHE_DSTORAGE_LAND_PROTECT",
    "ROCKSTCHE_DSTORAGE_ECORES",
    "ROCKSTCHE_DSTORAGE_TOPOLOGY_V2",
    "ROCKSTCHE_INFLATE_CACHE_MB",
    "ROCKSTCHE_INFLATE_STATS",
    "ROCKSTCHE_ARENA_KEEP",
    // How long streamed title memory stays committed between hand-outs.
    "ROCKSTCHE_STREAM_KEEP_COMMIT",
    "ROCKSTCHE_SUBRENDER_WORKERS",
    "ROCKSTCHE_ASYNC_COMPUTE",
    "ROCKSTCHE_ASYNC_PRELUDE_SPLIT",
    "ROCKSTCHE_CARD_CLOCK",
    "ROCKSTCHE_HEAP_DIRECT",
    "ROCKSTCHE_HEAP_DIRECT_SHARDED",
    "ROCKSTCHE_HEAP_SCATTER",
    "ROCKSTCHE_HEAP_GAP",
    // Which queue runs the same upload copies.
    "ROCKSTCHE_PRELUDE_UPLOADS",
    "ROCKSTCHE_COPY_QUEUE_PARALLEL",
    "ROCKSTCHE_COMPUTE_RUN",
    "ROCKSTCHE_WINE_STATIC_SAMPLER_ORDER", "ROCKSTCHE_WINE_RESERVED_PAGES",
    "ROCKSTCHE_DSTORAGE_STORE_ZLIB",
    "ROCKSTCHE_DSTORAGE_ZLIB_CAP_MB",
    "ROCKSTCHE_DSTORAGE_ZLIB_RECLAIM",
    "ROCKSTCHE_INFLATE",
    "ROCKSTCHE_DSTORAGE_CACHE_CHECK",
    "ROCKSTCHE_STAGED_MEMO",
    "ROCKSTCHE_DEPTH_READ_STICKY",
    "ROCKSTCHE_CARRY_STREAM_ISOLATE",
    "ROCKSTCHE_TRANSIENT_SKIP_RETIRED",
    "ROCKSTCHE_TRANSIENT_TABLE_CACHE",
    "ROCKSTCHE_TRANSIENT_KEEP_ON_STREAM",
    "ROCKSTCHE_STAND_PREFETCH",
    "ROCKSTCHE_BUNDLE_RECORD_CACHE",
    "ROCKSTCHE_DSP_SIMD",
    "ROCKSTCHE_OBJECT_DIRECT",
    "ROCKSTCHE_BARRIER_MERGE",
    "ROCKSTCHE_TRANSITION_RUNS",
    "ROCKSTCHE_COALESCE_LIST_BARRIERS",
    "ROCKSTCHE_COALESCE_MIXED_BARRIERS",
    "ROCKSTCHE_STRIPED_SWEEP",
    "ROCKSTCHE_VIEW_STRIPES",
    "ROCKSTCHE_UPLOAD_TAILS",
    "ROCKSTCHE_SHED_DXIL",
    "ROCKSTCHE_COMPACT_TEXTURES",
    "ROCKSTCHE_COMPACT_TIMING",
    "ROCKSTCHE_GPU_DETILE",
    "ROCKSTCHE_DLSS_KEEP_SR",
    "ROCKSTCHE_RR_HOLD_FRAMES",
    "ROCKSTCHE_RR_SPECULAR_MOTION",
    "ROCKSTCHE_RR_HIT",
    "ROCKSTCHE_RR_CAMERA",
    "ROCKSTCHE_RR_CHECK",
    "ROCKSTCHE_DLSS_BIAS_MASK",
    "ROCKSTCHE_DLSS_MASK_COMBINE",
    "ROCKSTCHE_MMCSS_RELAY",
    "ROCKSTCHE_RESET_TARGET_VIEWS",
    "ROCKSTCHE_ALIAS_TILED",
    "ROCKSTCHE_ALIAS_SHARE",
    "ROCKSTCHE_ALIAS_OWN",
    "ROCKSTCHE_ALIAS_WHOLE",
    "ROCKSTCHE_ALIAS_SHARE_MIN",
    // SDK discovery paths do not change the title's pipeline descriptions.
    "ROCKSTCHE_DLSS_PATH",
    "ROCKSTCHE_DLSS_INT8_DIR",
    "ROCKSTCHE_STREAMLINE_DIR",
    "ROCKSTCHE_FSR_PATH",
    "ROCKSTCHE_XESS_PATH",
    "ROCKSTCHE_LATEWARP_PATH",
    // Run-time only; no shader or blob changes.
    "ROCKSTCHE_KIND_LOOKUP_GUARD",
    // Exit policy has no effect on pipeline descriptions.
    "ROCKSTCHE_CLEAN_EXIT",
    "ROCKSTCHE_CLEAN_EXIT_TIMEOUT_MS",
    // Serializes a PSO's first bind at run time. Pipelines and blobs are unchanged (#2624).
    "ROCKSTCHE_PSO_FIRST_BIND_LOCK",
    // CPU scheduling, audio, streaming and promoted-stage cache knobs.
    "ROCKSTCHE_DISABLE_ECOQOS",
    "ROCKSTCHE_PROMOTED_STAGE_CACHE",
    "ROCKSTCHE_PROMOTED_CONTENT_REPLAY",
    // Which of a list's own slots show a view: the same descriptors.
    "ROCKSTCHE_VIEW_CACHE_HOST_KEY",
    "ROCKSTCHE_HEAP_PASS_DEFER_WAIT",
    "ROCKSTCHE_ENTRY_BUSY_DIRECT",
    "ROCKSTCHE_TEXEVENT_THREADS",
    "ROCKSTCHE_XMA_SIMD",
    "ROCKSTCHE_SUBRENDER_LPT",
    "ROCKSTCHE_SUBRENDER_FAST_POP",
    "ROCKSTCHE_SUBRENDER_A2_FIRST",
    "ROCKSTCHE_SUBRENDER_BOOST_PRIORITY",
    "ROCKSTCHE_SUBRENDER_WAVE_BOOST",
    "ROCKSTCHE_SUBRENDER_TARGETED_WAKE",
    "ROCKSTCHE_SUBRENDER_LATE_PRODUCER",
    "ROCKSTCHE_SUBRENDER_SKIP_YIELD",
    "ROCKSTCHE_SUBRENDER_DEFER_WAKE",
    "ROCKSTCHE_LPT_HOIST_DEP",
    "ROCKSTCHE_LPT_DYNAMIC_POP",
    "ROCKSTCHE_LIGHTING_SPLIT",
    "ROCKSTCHE_LIGHTING_SPLIT_3WAY",
    "ROCKSTCHE_LIGHTING_SPLIT_4WAY",
    "ROCKSTCHE_LIGHTING_3WAY_SYNC",
    "ROCKSTCHE_LIGHTING_A1_SYNC",
    "ROCKSTCHE_LIGHTING_BOOST",
    "ROCKSTCHE_LIGHTING_PROF",
    "ROCKSTCHE_P11_SPLIT",
    "ROCKSTCHE_RT_PHASE_BOOST",
    "ROCKSTCHE_RT_COMPACT_PREBUILT",
    "ROCKSTCHE_RT_COMPACT_MOST",
    "ROCKSTCHE_RT_SLAB_HEAPS",
    // Read at run time only, never by the translator or a host description:
    // the Streamline swap chain's buffer count (`streamline`), whether helper
    // lists join the submission's batch (`host`), whether a dispatch tracing
    // an unbuilt top level is dropped (`rt`) and the camera-turn patch of the
    // title's code (`hooks`). (The display mode, DLSS jitter, PlayStation pad
    // and cache folder switches are in #2051 and #304.)
    "ROCKSTCHE_SL_BUFFERS",
    "ROCKSTCHE_FG_SPIN_US",
    "ROCKSTCHE_FG_AHEAD",
    "ROCKSTCHE_FG_QUEUE",
    "ROCKSTCHE_TEX_DISTANCE",
    "ROCKSTCHE_MODMENU",
    // Which of two passes AMD's generator is given; no pipeline of the title's.
    "ROCKSTCHE_FG_CAR_FIX",
    "ROCKSTCHE_FG_EDGE_FIX",
    // Diagnostics: how the card's memory is shared out.
    "ROCKSTCHE_PRETEND_CARD_MB",
    "ROCKSTCHE_COALESCE_SENDS",
    "ROCKSTCHE_DROP_UNBUILT_RT",
    "ROCKSTCHE_TURN_LIMIT",
    // Recovery from faults in the title's scripts (`rockstche-loader`).
    "ROCKSTCHE_SCRIPT_GUARD",
    // Window placement only. HDR still counts separately.
    "ROCKSTCHE_DISPLAY",
    "ROCKSTCHE_WINDOW_MEMORY",
    // The size put out: read by the title's window, its upscaler and the
    // memory's budgets, by no pipeline's description.
    "ROCKSTCHE_RESOLUTION",
    // What the launcher says of a run (`apps/rockstche` `play`): the game's
    // folder, its choices as said in the log, and that the run was prepared.
    "ROCKSTCHE_GAME_DIR",
    "ROCKSTCHE_GIVEN",
    "ROCKSTCHE_PLAYING",
    // Which FSR upscales, and the files of our own frame generator.
    "ROCKSTCHE_FSR_VERSION",
    "ROCKSTCHE_CHIMAS_PESOS",
];
/// Nor do those with these prefixes.
const RUNTIME_ONLY_PREFIXES: [&str; 3] = ["ROCKSTCHE_PRELOAD_", "ROCKSTCHE_LOG_", "ROCKSTCHE_FRAME_WARP"];

/// `ROCKSTCHE_WARM_MANIFEST`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Off,
    On,
    Verify,
}

/// The words `ROCKSTCHE_WARM_MANIFEST` takes.
const WORDS: [&str; 9] = ["0", "off", "false", "no", "1", "on", "true", "yes", "verify"];

/// `ROCKSTCHE_WARM_MANIFEST`'s mode: on unless an off word or `verify`; a value
/// that is none of [`WORDS`] warns and is on.
fn parse_mode(value: Option<&OsStr>) -> Mode {
    let Some(raw) = value else { return Mode::On };
    let lossy = raw.to_string_lossy();
    let said = lossy.trim();
    if said.is_empty() {
        return Mode::On;
    }
    match WORDS.iter().copied().find(|w| w.eq_ignore_ascii_case(said)) {
        Some("0" | "off" | "false" | "no") => Mode::Off,
        Some("verify") => Mode::Verify,
        Some(_) => Mode::On,
        None => {
            tracing::warn!(
                "ROCKSTCHE_WARM_MANIFEST: {raw:?} is none of {}; ignored",
                WORDS.join(", ")
            );
            Mode::On
        }
    }
}

/// What `Pending::make` does with a pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Warm {
    /// Describes and makes it as without a manifest (`blobs::unless_on_disk`).
    Normal,
    /// Passes it over: its blob is on disk under the name the manifest has.
    Skip,
    /// Describes it as without a manifest and checks the name against it.
    Verify,
}

/// What `Pending::make` does with a pipeline made only for its blob
/// (`warming`), given whether the manifest has a name for it (`listed`) and
/// whether a blob of that name is on disk.
pub(crate) fn warm_decision(mode: Mode, warming: bool, listed: bool, on_disk: bool) -> Warm {
    if !warming || !listed || !on_disk {
        return Warm::Normal;
    }
    match mode {
        Mode::Off => Warm::Normal,
        Mode::On => Warm::Skip,
        Mode::Verify => Warm::Verify,
    }
}

/// Pipelines passed over by the manifest, and entries `verify` found wrong.
pub(crate) static SKIPPED: AtomicU64 = AtomicU64::new(0);
pub(crate) static MISMATCHED: AtomicU64 = AtomicU64::new(0);

type Entries = HashMap<[u8; 16], [u8; 16]>;

struct Loaded {
    generation: u64,
    mode: Mode,
    path: PathBuf,
    identity: [u8; IDENTITY],
    state: Mutex<State>,
    trial: Trial,
    trimmed: Once,
}

/// Checks a sample of the manifest in every run: the first
/// [`Trial::FIRST`] entries asked for and one in 256 of the rest, spread over
/// the whole startup queue by their keys. Each run takes others.
#[derive(Default)]
struct Trial {
    /// The first byte of the keys this run checks.
    slice: u8,
    asked: AtomicU64,
    checked: AtomicU64,
    wrong: AtomicU64,
    /// It failed: the entries were dropped, once.
    dropped: AtomicBool,
}

impl Trial {
    const FIRST: u64 = 64;

    fn new() -> Self {
        let now = std::time::UNIX_EPOCH.elapsed().map_or(0, |t| t.as_nanos());
        Self { slice: blake3::hash(&now.to_le_bytes()).as_bytes()[0], ..Self::default() }
    }

    fn takes(&self, key: &str) -> bool {
        self.asked.fetch_add(1, Ordering::Relaxed) < Self::FIRST
            || hex16(key).is_some_and(|key| key[0] == self.slice)
    }

    /// Counts a checked entry. Whether the manifest is of other code: at
    /// least four wrong, and one in fifty. A single entry can differ on its
    /// own, and is replaced on its own.
    fn fails(&self, right: bool) -> bool {
        let checked = self.checked.fetch_add(1, Ordering::Relaxed) + 1;
        let wrong = self.wrong.fetch_add(u64::from(!right), Ordering::Relaxed) + u64::from(!right);
        !right && wrong >= 4 && wrong * 50 >= checked
    }
}

struct State {
    entries: Entries,
    /// Changed since the file was read or written.
    dirty: bool,
}

static MANIFEST: OnceLock<Loaded> = OnceLock::new();
/// One save at a time, in the order their contents were taken.
static FLUSHING: Mutex<()> = Mutex::new(());

fn state(loaded: &Loaded) -> std::sync::MutexGuard<'_, State> {
    loaded.state.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads the manifest of this build, if it is on (`make::listed`, before
/// the listed pipelines are queued; until then every pipeline is made as
/// without one).
pub(crate) fn load() {
    if MANIFEST.get().is_some() {
        return;
    }
    let mode = parse_mode(std::env::var_os("ROCKSTCHE_WARM_MANIFEST").as_deref());
    if mode == Mode::Off {
        tracing::info!("pipeline warm manifest: off (ROCKSTCHE_WARM_MANIFEST)");
        return;
    }
    let Some(dir) = super::blobs::entries_dir() else {
        tracing::debug!("pipeline warm manifest: off, the pipelines' blobs are not kept on disk");
        return;
    };
    let began = std::time::Instant::now();
    if crate::host::host().is_none() || !crate::shader_cache::check_warm_index() {
        return;
    }
    let generation = rockstche_shader::emit::settings_generation();
    let Some(identity) = identity_now(dir) else { return };
    let (loaded, found) = load_from(dir, identity, mode);
    if generation != loaded.generation || !crate::shader_cache::check_warm_index() {
        return;
    }
    let count = state(&loaded).entries.len();
    if MANIFEST.set(loaded).is_err() {
        return;
    }
    if super::evidence::session().is_some() && found == "current" {
        let _ = ORIGINAL_ENTRIES.set(count);
    }
    let ms = began.elapsed().as_millis() as u64;
    if count > 0 {
        tracing::info!(
            entries = count,
            file = found,
            ?mode,
            ms,
            "pipeline warm manifest: loaded, pipelines with a blob on disk are passed over undescribed"
        );
        if mode == Mode::On {
            super::make::warm_manifest_loaded();
        }
    } else {
        tracing::info!(file = found, ?mode, ms, "pipeline warm manifest: no entries");
    }
}

fn manifest_path(dir: &Path, identity: &[u8; IDENTITY]) -> PathBuf {
    let hex = blake3::Hash::from_bytes(*identity).to_hex();
    dir.join(format!("{FILE_PREFIX}{hex}.bin"))
}

/// Rebuild missing or invalid manifests from the usual pipeline descriptions.
/// Leave both forms of unchecked v1 manifest untouched for downgrades.
fn load_from(dir: &Path, identity: [u8; IDENTITY], mode: Mode) -> (Loaded, &'static str) {
    let path = manifest_path(dir, &identity);
    let read = match std::fs::read(&path) {
        Ok(bytes) => decode(&bytes, &identity).ok_or("invalid manifest"),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Err("none"),
        Err(e) => {
            tracing::warn!(error = %e, path = %path.display(), "pipeline warm manifest: not read, written anew");
            Err("unreadable")
        }
    };
    let (entries, found) = match read {
        Ok(entries) => {
            // A fully warm configuration can run for months without a
            // checkpoint. Count a successful load for retention too, once
            // per process. Read-only caches remain usable.
            if path.symlink_metadata().is_ok_and(|m| m.is_file())
                && let Ok(file) = File::options().write(true).open(&path)
            {
                let _ = file.set_modified(std::time::SystemTime::now());
            }
            (entries, "current")
        }
        Err(reason) => (Entries::new(), reason),
    };
    let state = Mutex::new(State { entries, dirty: false });
    let loaded = Loaded {
        generation: rockstche_shader::emit::settings_generation(),
        mode,
        path,
        identity,
        state,
        trial: Trial::new(),
        trimmed: Once::new(),
    };
    (loaded, found)
}

fn active() -> Option<&'static Loaded> {
    MANIFEST.get().filter(|loaded| {
        loaded.generation == rockstche_shader::emit::settings_generation() && crate::shader_cache::warm_index_allowed()
    })
}

// Never count entries built or published during this run as warm reuse.
static ORIGINAL_ENTRIES: OnceLock<usize> = OnceLock::new();

pub(super) fn original_entries() -> Option<usize> {
    active()?;
    ORIGINAL_ENTRIES.get().copied()
}

/// The mode of a loaded manifest; [`Mode::Off`] without one.
pub(crate) fn mode() -> Mode {
    active().map_or(Mode::Off, |loaded| loaded.mode)
}

/// The blob's name the manifest has for the title pipeline with `key`.
pub(crate) fn expected(key: &str) -> Option<String> {
    let loaded = active()?;
    let key = hex16(key)?;
    let name = *state(loaded).entries.get(&key)?;
    Some(to_hex(&name))
}

/// The title pipeline with `key` was made, loaded or passed over under the
/// blob's name `name` (`blobs::take_last_name`). A key or name that is not
/// 32 lower-case hex digits is not kept. A name that holds this run's own
/// static sampler places (`run_own`, `super::samplers::take_run_own`) is not
/// kept either, and drops the key's entry: a later run never reads that blob,
/// and would pass the pipeline over for an older one of another name.
pub(crate) fn note(key: &str, name: Option<String>, run_own: bool) {
    let Some(loaded) = active() else { return };
    let mut state = state(loaded);
    if described_into(&mut state.entries, key, name.as_deref(), run_own) {
        state.dirty = true;
    }
}

/// [`note`] in `entries`; whether that changed them.
fn described_into(entries: &mut Entries, key: &str, name: Option<&str>, run_own: bool) -> bool {
    if run_own {
        return hex16(key).is_some_and(|key| entries.remove(&key).is_some());
    }
    name.is_some_and(|name| note_into(entries, key, name))
}

/// Puts `key`'s `name` in `entries`; whether that changed them.
fn note_into(entries: &mut Entries, key: &str, name: &str) -> bool {
    let (Some(key), Some(name)) = (hex16(key), hex16(name)) else { return false };
    entries.insert(key, name) != Some(name)
}

/// Drops the entry of the title pipeline with `key`.
pub(crate) fn forget(key: &str) {
    let (Some(loaded), Some(key)) = (active(), hex16(key)) else { return };
    let mut state = state(loaded);
    if state.entries.remove(&key).is_some() {
        state.dirty = true;
    }
}

/// What [`warm_decision`] said, with [`Warm::Verify`] for the entries of the
/// [`Trial`].
pub(crate) fn tried(decision: Warm, key: &str) -> Warm {
    if decision == Warm::Skip && active().is_some_and(|loaded| loaded.trial.takes(key)) {
        return Warm::Verify;
    }
    decision
}

/// Whether the name the pipeline with `key` was described under (`actual`)
/// is the one the manifest has; a mismatch is counted and said. Drops every
/// entry once the [`Trial`] fails.
pub(crate) fn verified(key: &str, expected: &str, actual: Option<&str>) -> bool {
    let right = actual == Some(expected);
    if let Some(loaded) = active()
        && loaded.mode == Mode::On
        && loaded.trial.fails(right)
        // Once: workers go on to note the right names.
        && !loaded.trial.dropped.swap(true, Ordering::Relaxed)
    {
        let mut state = state(loaded);
        let entries = std::mem::take(&mut state.entries).len();
        state.dirty = true;
        drop(state);
        tracing::warn!(entries, "pipeline warm manifest: its names are not this build's, made anew");
    }
    if right {
        return true;
    }
    let n = MISMATCHED.fetch_add(1, Ordering::Relaxed);
    if n < 16 {
        tracing::warn!(
            pipeline = key,
            expected,
            actual = actual.unwrap_or("none"),
            "pipeline warm manifest: an entry names another blob than the pipeline's, it is replaced"
        );
    }
    false
}

/// A change of the pipeline code can rebuild the manifest entirely from existing
/// blobs. Neither new blob writes nor new title creations are required.
pub(super) fn waiting() -> bool {
    active().is_some_and(|loaded| state(loaded).dirty)
}

/// Writes the manifest if it changed (`blobs::save_created`): the number of
/// entries written, `None` without a manifest or a change. A failed write
/// is tried again at the next save.
pub(crate) fn flush() -> Option<io::Result<usize>> {
    let loaded = active()?;
    // Entries passed over before a failed trial are gone from the manifest,
    // but their blobs may be right. The next run describes and lists them;
    // until then nothing may be collected as unlisted.
    let drained = crate::cache_gc::ready() && !loaded.trial.dropped.load(Ordering::Relaxed);
    let result = flush_loaded(loaded);
    if drained && !matches!(result, Some(Err(_))) && !state(loaded).dirty {
        // A no-op checkpoint can be a fully warm start. GC independently
        // requires this exact snapshot to exist and verify on disk.
        crate::cache_gc::schedule(&loaded.path, decode, write_whole, || {
            active().is_some() && super::blobs::gc_idle()
        }, super::blobs::gc_removed);
    }
    result
}

fn flush_loaded(loaded: &Loaded) -> Option<io::Result<usize>> {
    let _one = FLUSHING.lock().unwrap_or_else(|e| e.into_inner());
    let (count, mut bytes) = {
        let mut state = state(loaded);
        if !state.dirty {
            return None;
        }
        state.dirty = false;
        let entries = state.entries.iter().map(|(k, v)| (*k, *v));
        (entries.len(), snapshot(&loaded.identity, entries))
    };
    finish_snapshot(&mut bytes);
    match write_whole(&loaded.path, &bytes) {
        Ok(()) => {
            loaded.trimmed.call_once(|| trim_manifests(&loaded.path));
            tracing::debug!(
                entries = count,
                skipped = SKIPPED.load(Ordering::Relaxed),
                mismatched = MISMATCHED.load(Ordering::Relaxed),
                "pipeline warm manifest: written"
            );
            Some(Ok(count))
        }
        Err(e) => {
            state(loaded).dirty = true;
            Some(Err(e))
        }
    }
}

/// Retention only needs to recognize our own files. Reuse also requires the digest.
fn matches_header(header: &[u8; HEADER], identity: &[u8; IDENTITY]) -> bool {
    header.starts_with(MAGIC) && header[MAGIC.len()..] == identity[..]
}

/// Verify the entire snapshot before trusting any mapping.
fn decode(bytes: &[u8], identity: &[u8; IDENTITY]) -> Option<Entries> {
    let (body, digest) = bytes.split_last_chunk::<{ blake3::OUT_LEN }>()?;
    let (header, payload) = body.split_first_chunk::<HEADER>()?;
    let (records, tail) = payload.as_chunks::<RECORD>();
    if !matches_header(header, identity) || !tail.is_empty() || blake3::hash(body).as_bytes() != digest {
        return None;
    }
    let mut entries = Entries::with_capacity(records.len());
    let mut previous = None;
    for record in records {
        let (key, name) = record.split_first_chunk::<16>()?;
        if previous.is_some_and(|last| last >= key) {
            return None;
        }
        previous = Some(key);
        entries.insert(*key, name.try_into().ok()?);
    }
    Some(entries)
}

/// Copy the records directly into the file buffer while holding the state lock.
/// Allocate the digest space now so we can finish the snapshot in place.
fn snapshot(
    identity: &[u8; IDENTITY],
    entries: impl ExactSizeIterator<Item = ([u8; 16], [u8; 16])>,
) -> Vec<u8> {
    let end = HEADER + entries.len() * RECORD;
    let mut bytes = vec![0; end + blake3::OUT_LEN];
    bytes[..MAGIC.len()].copy_from_slice(MAGIC);
    bytes[MAGIC.len()..HEADER].copy_from_slice(identity);
    let (records, _) = bytes[HEADER..end].as_chunks_mut::<RECORD>();
    for (record, (key, name)) in records.iter_mut().zip(entries) {
        record[..16].copy_from_slice(&key);
        record[16..].copy_from_slice(&name);
    }
    bytes
}

/// Sort and hash after releasing the state lock. Reading each unique key
/// as big-endian preserves the v2 byte order without comparing blob names.
fn finish_snapshot(bytes: &mut [u8]) {
    let (body, digest) = bytes.split_at_mut(bytes.len() - blake3::OUT_LEN);
    let (records, tail) = body[HEADER..].as_chunks_mut::<RECORD>();
    debug_assert!(tail.is_empty());
    records.sort_unstable_by_key(|record| u128::from_be_bytes(*record.first_chunk().unwrap()));
    digest.copy_from_slice(blake3::hash(body).as_bytes());
}

/// Writes `bytes` to a temporary name beside `path`, renamed over it when
/// whole: the file under `path` is always a whole one.
fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let written = File::create(&tmp)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_data()
        })
        .and_then(|()| std::fs::rename(&tmp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// Best effort after the first successful publication. Keep this file and
/// the most recently used others. Never walk blob buckets or touch the
/// older formats, temporary files, links or a file whose header doesn't match.
fn trim_manifests(current: &Path) {
    let Some(dir) = current.parent() else { return };
    let Ok(files) = std::fs::read_dir(dir) else { return };
    let mut others: Vec<_> = files.flatten().filter_map(|file| {
        let name = file.file_name();
        let hex = name.to_str()?.strip_prefix(FILE_PREFIX)?.strip_suffix(".bin")?;
        let identity = *blake3::Hash::from_hex(hex).ok()?.as_bytes();
        let path = file.path();
        if path == current || path != manifest_path(dir, &identity) || !file.file_type().ok()?.is_file() {
            return None;
        }
        Some((file.metadata().ok()?.modified().ok()?, path, identity))
    }).collect();
    if others.len() < KEEP_MANIFESTS {
        return;
    }
    others.sort_unstable();
    let mut kept = 1;
    for (modified, path, identity) in others.into_iter().rev() {
        let mut header = [0; HEADER];
        if File::open(&path).and_then(|mut f| f.read_exact(&mut header)).is_err()
            || !matches_header(&header, &identity)
        {
            continue;
        }
        if kept < KEEP_MANIFESTS {
            kept += 1;
            continue;
        }
        // Another process may have replaced this manifest during the scan.
        if std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.modified().ok() == Some(modified)) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// 32 lower-case hex digits as 16 bytes; `None` for anything else.
fn hex16(text: &str) -> Option<[u8; 16]> {
    let digits = text.as_bytes();
    if digits.len() != 32 {
        return None;
    }
    let nibble = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    let mut bytes = [0u8; 16];
    for (byte, pair) in bytes.iter_mut().zip(digits.chunks_exact(2)) {
        *byte = (nibble(pair[0])? << 4) | nibble(pair[1])?;
    }
    Some(bytes)
}

fn to_hex(bytes: &[u8; 16]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::with_capacity(32), |mut text, b| {
        let _ = write!(text, "{b:02x}");
        text
    })
}

/// What a blob's name follows from, beyond the title pipeline's key.
#[derive(Clone)]
struct Parts {
    /// The blobs' folder (adapter, driver and PIX mode, or vkd3d-proton's host).
    dir: Vec<u8>,
    /// [`PIPELINE_CODE`]: the translator, the host's description of a pipeline
    /// and the other sources a name follows from.
    code: &'static str,
    /// The translation's settings ([`translation_settings`]); its sources
    /// are in [`Parts::code`].
    translation: [u8; 32],
    /// The screen effects left out (`crate::shader_cache::postfx_asked`):
    /// given by the settings file, not the environment, they change the
    /// translation of the programs they strip and drop their replacements.
    postfx: Strips,
    diagnostics: bool,
    /// The shader replacements (`crate::shader_replace::identity`).
    replacements: [u8; 32],
    /// What the static samplers' places in a name are this run
    /// (`super::samplers::identity`): the list's, none, or this run's own.
    samplers: &'static [u8],
    /// Whether the static samplers filter at 16x (`crate::sampler::aniso16`):
    /// asked by the settings file or the environment.
    aniso16: bool,
    /// The loaded D3D12 runtime's modules: path and bytes.
    modules: [Vec<u8>; 2],
    /// The `ROCKSTCHE_` and `VKD3D_` variables that may change a description.
    env: Vec<(Vec<u8>, Vec<u8>)>,
}

impl Parts {
    fn identity(&self) -> [u8; IDENTITY] {
        let mut hash = blake3::Hasher::new();
        let mut part = |bytes: &[u8]| {
            hash.update(&(bytes.len() as u64).to_le_bytes());
            hash.update(bytes);
        };
        part(VERSION);
        part(&self.dir);
        part(self.code.as_bytes());
        part(&self.translation);
        let postfx = self.postfx;
        part(&[postfx.vignette, postfx.gradient, postfx.dof, postfx.heat_haze].map(u8::from));
        // (only when left out, so a manifest made before this effect was known stays good)
        if postfx.film_grain {
            part(b"film grain left out");
        }
        if postfx.sun_shadow_half {
            part(b"sun shadow half");
        }
        if postfx.sun_shadow_full {
            part(b"sun shadow full");
        }
        part(&[u8::from(self.diagnostics)]);
        part(&self.replacements);
        part(self.samplers);
        part(&[u8::from(self.aniso16)]);
        for module in &self.modules {
            part(module);
        }
        part(&(self.env.len() as u64).to_le_bytes());
        for (key, value) in &self.env {
            part(key);
            part(value);
        }
        *hash.finalize().as_bytes()
    }
}

/// This run's identity, `None` (no manifest) without a host.
fn identity_now(dir: &Path) -> Option<[u8; IDENTITY]> {
    // Key the same active shadow variant as the pipeline workers. Without a
    // selected adapter there is no reliable replacement identity to reuse.
    crate::host::host()?;
    let parts = Parts {
        dir: dir.as_os_str().as_encoded_bytes().to_vec(),
        code: PIPELINE_CODE,
        translation: translation_settings(),
        // The settings file is read before the title runs (`rockstche_hle::settings::load`),
        // so before its first pipeline loads the manifest (`make::listed`).
        postfx: crate::shader_cache::postfx_asked(),
        diagnostics: cfg!(feature = "diagnostics"),
        replacements: crate::shader_replace::identity(),
        // After the host is made: its device primes the samplers.
        samplers: super::samplers::identity(),
        aniso16: crate::sampler::aniso16(),
        modules: [module("d3d12.dll"), module("D3D12Core.dll")],
        env: blob_env(std::env::vars_os()),
    };
    Some(parts.identity())
}

/// The settings a translation runs with, matching `crate::shader_cache::build`.
fn translation_settings() -> [u8; 32] {
    crate::shader_cache::translation_settings()
}

#[cfg(test)]
fn translation_settings_for(settings: &rockstche_shader::emit::EffectiveSettings) -> [u8; 32] {
    rockstche_shader::emit::settings_hash(settings)
}

/// The loaded module `name`: its path and the bytes of its file, or that it
/// is not loaded.
fn module(name: &str) -> Vec<u8> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
    const ROOM: usize = 32_768;
    let mut out = name.as_bytes().to_vec();
    let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    // SAFETY: a terminated name; no reference is taken.
    let handle = unsafe { GetModuleHandleW(wide.as_ptr()) };
    if handle.is_null() {
        out.extend_from_slice(b": not loaded");
        return out;
    }
    let mut path = vec![0u16; ROOM];
    // SAFETY: a module's handle and a buffer of the length given.
    let length = unsafe { GetModuleFileNameW(handle, path.as_mut_ptr(), ROOM as u32) } as usize;
    let Some(path) = path.get(..length).filter(|p| !p.is_empty() && p.len() < ROOM) else {
        out.extend_from_slice(b": no path");
        return out;
    };
    let path = PathBuf::from(OsString::from_wide(path));
    out.extend_from_slice(b": ");
    out.extend_from_slice(path.as_os_str().as_encoded_bytes());
    match module_bytes(&path) {
        Ok(identity) => {
            out.push(1);
            out.extend_from_slice(&identity);
        }
        Err(e) => {
            out.push(0);
            out.extend_from_slice(format!(" unreadable {:?}", e.kind()).as_bytes());
        }
    }
    out
}

/// The bytes of the file at `path`, hashed: a replaced module changes this
/// even when its size and modification time are put back.
fn module_bytes(path: &Path) -> std::io::Result<[u8; 32]> {
    let mut file = File::open(path)?;
    let mut hash = blake3::Hasher::new();
    hash.update_reader(&mut file)?;
    Ok(*hash.finalize().as_bytes())
}

/// Whether the variable `key` may change what a pipeline is described as.
fn affects_blobs(key: &OsStr) -> bool {
    let key = key.to_string_lossy().to_ascii_uppercase();
    (key.starts_with("ROCKSTCHE_") || key.starts_with("VKD3D_"))
        // Shared translation settings include the override and the selected mask.
        && key != "ROCKSTCHE_AMD_FAST_FP"
        && !RUNTIME_ONLY.contains(&key.as_str())
        && !RUNTIME_ONLY_PREFIXES.iter().any(|prefix| key.starts_with(prefix))
}

/// Those of `vars` that [`affects_blobs`], sorted by name and value.
fn blob_env(vars: impl Iterator<Item = (OsString, OsString)>) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut env: Vec<_> = vars
        .filter(|(key, value)| {
            // Runtime carrier selection leaves base translation alone. Only
            // enabled variants require preparing a different set of PSOs.
            if ["ROCKSTCHE_INLINE_COMPUTE_BIND", "ROCKSTCHE_INLINE_COMPUTE_V2", "ROCKSTCHE_INLINE_GRAPHICS_BIND"]
                .iter().any(|name| key.eq_ignore_ascii_case(OsStr::new(name)))
            {
                value == "1"
            } else {
                affects_blobs(key)
            }
        })
        .map(|(key, value)| (key.as_encoded_bytes().to_vec(), value.as_encoded_bytes().to_vec()))
        .collect();
    env.sort();
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(identity: &[u8; IDENTITY], entries: Vec<([u8; 16], [u8; 16])>) -> Vec<u8> {
        let mut bytes = snapshot(identity, entries.into_iter());
        finish_snapshot(&mut bytes);
        bytes
    }

    mod cache_gc {
        use super::*;

        #[test]
        fn profile_b_preserves_profile_a_compute_blobs_past_grace() -> io::Result<()> {
            use std::fs;
            let dir = fixture("gc-profiles")?;
            let root = dir.join("pipelines/blobs");
            let a = manifest_path(&root, &[1; IDENTITY]);
            let b = manifest_path(&root, &[2; IDENTITY]);
            let hash = |kind| super::super::super::blobs::name(kind, b"root", &[b"program"], "state");
            let compute = hash("compute");
            let graphics = hash("graphics");
            let path = |key: &str| root.join(&key[..2]).join(&key[2..]);
            let old = std::time::SystemTime::now() - std::time::Duration::from_secs(8 * 86400);
            for key in [&compute, &graphics] {
                let file = path(key);
                fs::create_dir_all(file.parent().unwrap())?;
                let mut payload = b"VICBLOB1".to_vec();
                payload.extend(1u64.to_le_bytes());
                payload.extend([0; 17]);
                fs::write(&file, payload)?;
                File::options().write(true).open(&file)?.set_modified(old)?;
            }
            fs::write(&a, encode(&[1; IDENTITY], vec![(name(1), hex16(&graphics).unwrap())]))?;
            let run = |path: &Path| crate::cache_gc::test_collect(path, decode, write_whole, || true);
            assert_eq!(run(&a), Ok((0, 0)));
            fs::write(&b, encode(&[2; IDENTITY], vec![(name(1), name(2))]))?;
            assert_eq!(run(&b), Ok((0, 0)));
            assert!(path(&compute).exists() && path(&graphics).exists());
            // Even after manifest retention drops A, only the known graphics
            // name is eligible. No process-local compute set is involved.
            fs::remove_file(a)?;
            assert_eq!(run(&b), Ok((1, 0)));
            assert!(path(&compute).exists() && !path(&graphics).exists());
            fs::remove_dir_all(dir)
        }

        #[test]
        fn only_a_complete_live_union_authorizes_deletion() -> io::Result<()> {
            use std::fs;
            let dir = fixture("gc")?;
            let root = dir.join("pipelines/blobs");
            let bucket = root.join("01");
            fs::create_dir_all(&bucket)?;
            let current = manifest_path(&root, &[1; IDENTITY]);
            let other = manifest_path(&root, &[2; IDENTITY]);
            let blob = |n: u8| bucket.join(format!("{n:02x}").repeat(15));
            let key = |n| { let mut key = [n; 16]; key[0] = 1; key };
            let old = std::time::SystemTime::now() - std::time::Duration::from_secs(8 * 86400);
            let make_old = |path: &Path, bytes: &[u8]| -> io::Result<()> {
                fs::write(path, bytes)?;
                File::options().write(true).open(path)?.set_modified(old)
            };
            let mut payload = b"VICBLOB1".to_vec();
            payload.extend(1u64.to_le_bytes());
            payload.extend([0; 17]);
            for i in 1..=4 {
                make_old(&blob(i), &payload)?;
            }
            fs::write(blob(5), &payload)?;
            make_old(&blob(6).with_extension("tmp"), &payload)?;
            make_old(&blob(7), b"unrelated")?;
            make_old(&blob(8).with_extension("bin"), &payload)?;
            let shaders = dir.join("shaders/ab");
            fs::create_dir_all(&shaders)?;
            let shader = |n: u8| shaders.join(format!("{n:02x}").repeat(31));
            make_old(&shader(1), b"VSH4")?;
            make_old(&shader(2), b"VSH5")?;
            make_old(&shader(3), b"VSH6")?;
            fs::write(shader(4), b"VSH4")?;
            let run = |idle| crate::cache_gc::test_collect(&current, decode, write_whole, idle);
            let idle = || true;
            assert_eq!(run(idle), Err("missing current manifest"));
            fs::write(&other, encode(&[2; IDENTITY], vec![(name(1), key(2))]))?;
            assert_eq!(run(idle), Err("missing current manifest"));
            fs::write(&current, encode(&[1; IDENTITY], vec![]))?;
            assert_eq!(run(idle), Err("empty current manifest"));
            fs::write(&current, encode(&[1; IDENTITY], vec![(name(1), key(1))]))?;
            let valid = fs::read(&other)?;
            let mut corrupt = valid.clone();
            corrupt[HEADER] ^= 1;
            fs::write(&other, corrupt)?;
            assert_eq!(run(idle), Err("invalid retained manifest"));
            fs::write(&other, valid)?;
            assert_eq!(run(|| false), Err("pipeline work resumed"));
            // A previously validated profile is the only source of proof
            // that blobs 3, 5 and 8 ever belonged to graphics pipelines.
            let old_profile = manifest_path(&root, &[3; IDENTITY]);
            fs::write(&old_profile, encode(&[3; IDENTITY], vec![
                (name(1), key(3)), (name(2), key(5)), (name(3), key(8)),
            ]))?;
            assert_eq!(run(idle), Ok((0, 1)));
            fs::remove_file(old_profile)?;
            let history = root.join("gc-graphics-v1.bin");
            let saved = fs::read(&history)?;
            let mut damaged = saved.clone();
            damaged[8] ^= 1;
            fs::write(&history, damaged)?;
            assert_eq!(run(idle), Err("damaged graphics history"));
            assert!(blob(3).exists());
            fs::write(&history, saved)?;
            assert_eq!(run(idle), Ok((2, 0)));
            assert!(blob(1).exists() && blob(2).exists() && blob(4).exists());
            assert!(!blob(3).exists() && !blob(8).with_extension("bin").exists());
            assert!(blob(5).exists() && blob(6).with_extension("tmp").exists() && blob(7).exists());
            assert!(!shader(1).exists() && shader(2).exists() && shader(3).exists() && shader(4).exists());
            assert!(current.exists() && other.exists());
            fs::remove_dir_all(dir)
        }
    }

    #[test]
    fn checkpoint_sorts_by_the_full_key_and_preserves_key_name_pairs() {
        let identity = [7; IDENTITY];
        let entries = (0..513u32).rev().map(|n| {
            let key = u128::from(n);
            (key.to_be_bytes(), (!key).to_be_bytes())
        });
        let mut bytes = snapshot(&identity, entries);
        finish_snapshot(&mut bytes);
        let decoded = decode(&bytes, &identity).unwrap();
        assert_eq!(decoded.len(), 513);
        for key in 0..513u128 {
            assert_eq!(decoded[&key.to_be_bytes()], (!key).to_be_bytes());
        }
    }

    fn parts() -> Parts {
        Parts {
            dir: b"F:/cache/pipelines/blobs".to_vec(),
            code: "a",
            translation: [2; 32],
            postfx: Strips::default(),
            diagnostics: false,
            replacements: [3; 32],
            samplers: b"title places",
            aniso16: true,
            modules: [b"d3d12.dll: C:/w/d3d12.dll".to_vec(), b"D3D12Core.dll: not loaded".to_vec()],
            env: vec![(b"ROCKSTCHE_X".to_vec(), b"1".to_vec())],
        }
    }

    #[test]
    fn a_host_float_mode_changes_the_translation_identity() {
        let settings = rockstche_shader::emit::effective_settings();
        let with_bits = |bits| {
            let mut copy = settings.clone();
            copy.float_bits = bits;
            translation_settings_for(&copy)
        };
        assert_ne!(with_bits(0), with_bits(1));
        assert_ne!(with_bits(1), with_bits(0b111));
        assert_eq!(with_bits(0b101), with_bits(0b101));
    }

    #[test]
    fn the_pipeline_code_is_a_digest_and_not_the_version() {
        assert_eq!(PIPELINE_CODE.len(), 64);
        assert!(PIPELINE_CODE.bytes().all(|b| b.is_ascii_hexdigit()));
    }

    #[test]
    fn a_trial_takes_the_first_entries_and_a_spread_of_the_rest() {
        let trial = Trial::default();
        let key = |n: u32| blake3::hash(&n.to_le_bytes()).to_hex()[..32].to_owned();
        assert!((0..Trial::FIRST as u32).all(|n| trial.takes(&key(n))));
        // About one in 256 of a full list.
        let later = (1000..96_000).filter(|&n| trial.takes(&key(n))).count();
        assert!((250..500).contains(&later), "{later}");
        // Other runs take others.
        let next = Trial { slice: 1, ..Trial::default() };
        (0..Trial::FIRST).for_each(|_| assert!(next.takes("")));
        assert!(!next.takes(&"00".repeat(16)) && next.takes(&"01".repeat(16)));
    }

    #[test]
    fn a_trial_fails_for_other_code_and_not_for_a_few_entries() {
        let other = Trial::default();
        let verdicts: Vec<_> = (0..4).map(|_| other.fails(false)).collect();
        assert_eq!(verdicts, [false, false, false, true]);
        // One in a hundred of their own: replaced one by one.
        let same = Trial::default();
        for n in 0..1000 {
            assert!(!same.fails(n % 100 != 99), "{n}");
        }
        // A change that reaches one in ten is still found.
        let part = Trial::default();
        assert!((0..100).any(|n| part.fails(n % 10 != 9)));
    }

    #[test]
    fn only_entries_that_would_be_passed_over_are_tried() {
        for decision in [Warm::Normal, Warm::Verify] {
            assert_eq!(tried(decision, "00"), decision);
        }
    }

    #[test]
    fn every_part_changes_the_identity() {
        type Flip = fn(&mut Parts);
        let flips: [(&str, Flip); 18] = [
            ("dir", |p| p.dir.push(b'2')),
            ("pipeline code", |p| p.code = "b"),
            ("translation settings", |p| p.translation[0] ^= 1),
            ("depth of field left out", |p| p.postfx.dof = true),
            ("vignette left out", |p| p.postfx.vignette = true),
            ("dark edges left out", |p| p.postfx.gradient = true),
            ("heat haze left out", |p| p.postfx.heat_haze = true),
            ("film grain left out", |p| p.postfx.film_grain = true),
            ("diagnostics", |p| p.diagnostics = true),
            ("replacements", |p| p.replacements[5] ^= 1),
            ("samplers refused", |p| p.samplers = b"this run's places"),
            ("samplers unordered", |p| p.samplers = b"unordered"),
            ("the title's own anisotropy", |p| p.aniso16 = false),
            ("d3d12", |p| p.modules[0].push(b'!')),
            ("d3d12core", |p| p.modules[1] = b"D3D12Core.dll: C:/w/D3D12Core.dll".to_vec()),
            ("env value", |p| p.env[0].1 = b"2".to_vec()),
            ("env added", |p| p.env.push((b"VKD3D_CONFIG".to_vec(), b"fault".to_vec()))),
            ("env split", |p| p.env[0] = (b"ROCKSTCHE_X1".to_vec(), Vec::new())),
        ];
        let base = parts().identity();
        assert_eq!(base, parts().identity(), "deterministic");
        let mut seen = std::collections::HashSet::from([base]);
        for (name, flip) in flips {
            let mut p = parts();
            flip(&mut p);
            assert!(seen.insert(p.identity()), "{name} did not change the identity");
        }
    }

    #[test]
    fn clamp_hoist_and_unified_bind_do_not_key_shader_or_pipeline_settings() {
        for name in ["ROCKSTCHE_CLAMP_HOIST", "ROCKSTCHE_BIND_UNIFIED"] {
            for value in ["0", "1"] {
                assert!(blob_env([(OsString::from(name), OsString::from(value))].into_iter()).is_empty());
            }
        }
    }

    #[test]
    fn the_environment_leaves_out_runtime_knobs() {
        let vars = [
            "ROCKSTCHE_LOADED_DETILE", "ROCKSTCHE_SDL", "ROCKSTCHE_HDR_PAPER_WHITE", "ROCKSTCHE_HDR_MAX_NITS",
            "ROCKSTCHE_UPLOAD_ARENA_SHARED", "ROCKSTCHE_UPLOAD_ARENA_AHEAD", "ROCKSTCHE_HEAP_GROW_ONE", "ROCKSTCHE_UPLOAD_HEAP_RETAIN",
            "ROCKSTCHE_ASYNC_RESIDENT", "ROCKSTCHE_MIPS_READ_POOL", "ROCKSTCHE_TEXTURE_ALLOC_INFO_CACHE", "ROCKSTCHE_TEXHEAP_FAST_SEARCH",
            "ROCKSTCHE_GEOMETRY_CHUNK_MB", "ROCKSTCHE_GEOMETRY_FULLEST_FIRST",
            "ROCKSTCHE_FED_DIRECT", "ROCKSTCHE_RT_TRANSIENT_POOL",
            "ROCKSTCHE_RT_COMPACT_SEGREGATE", "ROCKSTCHE_RT_SCOPED_BARRIERS", "ROCKSTCHE_GUARD_RT_DISPATCH",
            "ROCKSTCHE_RT_PREBUILD_MEMO", "ROCKSTCHE_RT_SERIAL_BUILDS", "ROCKSTCHE_RT_BUILD_LOG", "ROCKSTCHE_INDIRECT_ADAPTIVE_SPLIT", "ROCKSTCHE_CLAMP_HOIST",
            "ROCKSTCHE_TEXTURE_ASYNC_UPLOAD", "ROCKSTCHE_CARD_PRELUDE", "ROCKSTCHE_BIND_UNIFIED",
            "ROCKSTCHE_SAFECOPY_SSE2_CUTOFF", "ROCKSTCHE_DSTORAGE_STARVATION_GUARD", "ROCKSTCHE_OPUS_AVX2_SILK", "ROCKSTCHE_HOT_FLAGS_CACHE",
            "ROCKSTCHE_THIN_BOOST_CAP_STREAMING", "ROCKSTCHE_THIN_STEAL_SMALLEST", "ROCKSTCHE_THIN_PREFIX_FLUSH",
            "ROCKSTCHE_STAGE_QUICK_META", "ROCKSTCHE_COPY_SIMPLE_FAST_WRITE", "ROCKSTCHE_COMPACT_TRANSIENT_CACHE",
            "ROCKSTCHE_EVIDENCE_TELEMETRY", "ROCKSTCHE_EVIDENCE_INVENTORY", "ROCKSTCHE_EVIDENCE_TEST_SOURCE_FALLBACK",
            "ROCKSTCHE_CARD_HEAP_MB", "ROCKSTCHE_TEX_BLOCK_MB", "ROCKSTCHE_COMPACT_TIMING", "ROCKSTCHE_COMPACT_TEXTURES",
            "ROCKSTCHE_PREPARE_FORCE_PIPELINES", "ROCKSTCHE_WEATHER",
            "ROCKSTCHE_PRELOAD", "ROCKSTCHE_PRELOAD_FLUSH_S", "ROCKSTCHE_KEEP_GRAPHICS_PIPELINES", "ROCKSTCHE_KEEP_DRAWN_PIPELINES",
            "ROCKSTCHE_KEEP_WORLD_LOAD", "ROCKSTCHE_QUAD_PREWARM", "ROCKSTCHE_QUAD_VARIANT_WAIT", "ROCKSTCHE_PIPELINE_BLOBS_MEMORY_MB",
            "ROCKSTCHE_PIPELINE_WAIT_MS", "ROCKSTCHE_PIPELINE_HOLD_PRIORITY", "ROCKSTCHE_WORKER_STACK_MB", "ROCKSTCHE_LOG",
            "ROCKSTCHE_LOG_FILE", "ROCKSTCHE_CARD_TIMES", "ROCKSTCHE_WARM_MANIFEST", "ROCKSTCHE_HIDE_PIPELINE_BANNER",
            "ROCKSTCHE_LOG_HITCH_DETAIL",
            "ROCKSTCHE_GAME_LANGUAGE", "ROCKSTCHE_WEATHER_FIX", "ROCKSTCHE_RAIN_FIX", "ROCKSTCHE_VSYNC", "ROCKSTCHE_NO_TEARING", "rockstche_log", "PATH", "ROCKSTCHEX",
            "ROCKSTCHE_SHADER_REPLACE", "VKD3D_CONFIG", "ROCKSTCHE_PRELOADX", "Rockstche_Pipeline_Blobs",
        ];
        let env = blob_env(vars.iter().rev().map(|k| (OsString::from(k), OsString::from("v"))));
        let names: Vec<&[u8]> = env.iter().map(|(k, _)| k.as_slice()).collect();
        assert_eq!(names, [&b"ROCKSTCHE_PRELOADX"[..], b"ROCKSTCHE_SHADER_REPLACE", b"Rockstche_Pipeline_Blobs", b"VKD3D_CONFIG"]);
    }

    #[test]
    fn view_stripes_only_changes_runtime_locking() {
        let base = parts();
        let with = |key: &str, value: &str| {
            let mut changed = base.clone();
            changed.env.extend(blob_env([(OsString::from(key), OsString::from(value))].into_iter()));
            changed.identity()
        };
        let absent = base.identity();
        assert_eq!(with("ROCKSTCHE_VIEW_STRIPES", "0"), absent);
        assert_eq!(with("ROCKSTCHE_VIEW_STRIPES", "1"), absent);
        assert_eq!(with("Rockstche_View_Stripes", "1"), absent);
        assert_ne!(with("ROCKSTCHE_VIEW_STRIPES_EXTRA", "1"), absent);
    }

    #[test]
    fn runtime_changes_reuse_entries_but_description_inputs_do_not() {
        let base = parts();
        let bytes = encode(&base.identity(), vec![(name(1), name(2))]);
        let with = |key: &str| {
            let mut changed = base.clone();
            changed.env.extend(blob_env([(OsString::from(key), OsString::from("1"))].into_iter()));
            decode(&bytes, &changed.identity())
        };
        for key in [
            "ROCKSTCHE_RESOLUTION", "ROCKSTCHE_GAME_DIR", "ROCKSTCHE_GIVEN", "ROCKSTCHE_PLAYING", "ROCKSTCHE_FSR_VERSION",
            "ROCKSTCHE_CHIMAS_PESOS",
            "ROCKSTCHE_LOADED_DETILE", "ROCKSTCHE_SDL", "ROCKSTCHE_HDR_PAPER_WHITE", "ROCKSTCHE_HDR_MAX_NITS", "ROCKSTCHE_HDR_REFRESH",
            "ROCKSTCHE_NO_TEARING", "ROCKSTCHE_RESIZABLE_BAR", "ROCKSTCHE_NO_LETTERBOX", "ROCKSTCHE_PERF_OVERLAY", "ROCKSTCHE_PANEL_SCALE", "ROCKSTCHE_PANEL_KEY", "ROCKSTCHE_COLOR_FILTER", "ROCKSTCHE_OVERLAY_THEME", "ROCKSTCHE_DLSS_PRESET", "ROCKSTCHE_RR_PRESET",
            "ROCKSTCHE_FG_SPIN_US", "ROCKSTCHE_FG_AHEAD", "ROCKSTCHE_TEX_DISTANCE", "ROCKSTCHE_MODMENU", "ROCKSTCHE_FG_CAR_FIX", "ROCKSTCHE_FG_EDGE_FIX", "ROCKSTCHE_XESS_FG", "Rockstche_Input_Script", "ROCKSTCHE_PROMPTS", "ROCKSTCHE_MNK_BINDINGS", "ROCKSTCHE_DS_TRIGGERS",
            "ROCKSTCHE_DS_TRIGGER_STRENGTH", "ROCKSTCHE_DS_TRIGGER_RUMBLE", "ROCKSTCHE_DS_HAPTICS", "ROCKSTCHE_DS_LIGHTBAR",
            "ROCKSTCHE_DS_TOUCHPAD", "ROCKSTCHE_DS_SDL", "ROCKSTCHE_OWNED", "ROCKSTCHE_DSTORAGE_CACHE_GB", "ROCKSTCHE_DSTORAGE_PRIORITY",
            "ROCKSTCHE_DSTORAGE_WORKERS", "ROCKSTCHE_DSTORAGE_BARRIER_PRIO", "ROCKSTCHE_DSTORAGE_LAND_PROTECT", "ROCKSTCHE_DSTORAGE_ECORES",
            "ROCKSTCHE_DSTORAGE_TOPOLOGY_V2",
            "ROCKSTCHE_DSTORAGE_ZLIB_ROTATE",
            "ROCKSTCHE_FRAME_BATCH_POOL",
            "ROCKSTCHE_FRAME_BATCH_RECOVERY",
            "ROCKSTCHE_SUBRENDER_WORKERS", "ROCKSTCHE_ADAPTIVE_MIP_LIMITS",
            "ROCKSTCHE_ASYNC_COMPUTE", "ROCKSTCHE_HOST_RAM_FLOOR_MB", "ROCKSTCHE_RECORD_PRIORITY", "ROCKSTCHE_TEXTURE_AT_CACHE",
            "ROCKSTCHE_PRIORITY_BOOST", "ROCKSTCHE_TITLE_PRIORITY_MAX", "ROCKSTCHE_CORES", "ROCKSTCHE_AUDIO_CORES", "ROCKSTCHE_AUDIO_LOGICAL_CAP",
            "ROCKSTCHE_AUDIO_BUFFER_MS", "ROCKSTCHE_AUDIO_MMCSS", "ROCKSTCHE_AUDIO_TIMING",
            "ROCKSTCHE_MIXER_CADENCE", "ROCKSTCHE_PIPELINE_RECOVERY", "ROCKSTCHE_RAIN_FIX",
            "ROCKSTCHE_PIPELINE_WORKERS", "ROCKSTCHE_IN_WORLD_PIPELINE_WORKERS", "ROCKSTCHE_PRELOAD_THREADS", "ROCKSTCHE_PRELOAD_CPU",
            "ROCKSTCHE_CONTROLS", "ROCKSTCHE_NV_COMPILER_PRIO", "ROCKSTCHE_LAZY_PIPELINES", "ROCKSTCHE_LAZY_DRAWN_REPLAY",
            "ROCKSTCHE_CUT_PSO_PRELOAD", "ROCKSTCHE_WARM_SIBLINGS",
            "ROCKSTCHE_DATA_DIR", "ROCKSTCHE_TILES_AFTER_COPIES", "ROCKSTCHE_COMPILER_GUARD", "ROCKSTCHE_AMD_FAST_FP",
            "ROCKSTCHE_SHADOW_SLABS", "ROCKSTCHE_COPY_SLAB", "ROCKSTCHE_DEFER_LISTS", "ROCKSTCHE_ALLOCATOR_RESETS",
            "ROCKSTCHE_DLSS_MASK_COMBINE", "ROCKSTCHE_KEPT_HOLES_CREDIT",
            "ROCKSTCHE_RESET_TARGET_VIEWS", "ROCKSTCHE_DLSS_BIAS_MASK", "ROCKSTCHE_ALIAS_SHARE", "ROCKSTCHE_ALIAS_OWN", "ROCKSTCHE_ALIAS_WHOLE", "ROCKSTCHE_ALIAS_SHARE_MIN",
            "ROCKSTCHE_PLACED_DROP_EVICT",
            "ROCKSTCHE_RR_MENU_PLAIN",
            "ROCKSTCHE_RESIDENCY_ALIAS_POOL", "ROCKSTCHE_RESIDENCY_IDLE_LOW",
            "ROCKSTCHE_POOL_PACK", "ROCKSTCHE_UHD_PACK", "ROCKSTCHE_SWAP_BUFFERS", "ROCKSTCHE_BUFFER_SEQ_ISOLATE", "ROCKSTCHE_PLACED_UNMAP_EVICT",
            "ROCKSTCHE_THIN_STREAM_YIELD", "ROCKSTCHE_THIN_THREADS", "ROCKSTCHE_THIN_EARLY_PRIORITY", "ROCKSTCHE_THIN_LARGEST_FIRST", "ROCKSTCHE_THIN_TRACE_MS",
            "ROCKSTCHE_DRIVER_CACHE_TRIM", "ROCKSTCHE_DRIVER_CACHE_WARM", "ROCKSTCHE_KEEP_MIN_FREE_MB", "ROCKSTCHE_INFLATE_CACHE_MB", "ROCKSTCHE_INFLATE_STATS", "ROCKSTCHE_ARENA_KEEP",
            "ROCKSTCHE_CAPTURE", "ROCKSTCHE_CAPTURE_FULLRES", "ROCKSTCHE_CAPTURE_WORLD", "ROCKSTCHE_CAPTURE_WORLD_EVERY",
            "ROCKSTCHE_CAPTURE_FRAMES",
            "ROCKSTCHE_REPLAY_CAPTURE", "ROCKSTCHE_REPLAY_AFTER", "ROCKSTCHE_REPLAY_LIVE", "ROCKSTCHE_REPLAY_UNPACED",
            "ROCKSTCHE_TABLE_REPLAY_CAPTURE", "ROCKSTCHE_TABLE_REPLAY_AFTER",
            "ROCKSTCHE_RR_RAW", "ROCKSTCHE_RR_IN_ORDER", "ROCKSTCHE_RR_HOLD_FRAMES", "ROCKSTCHE_RR_RAW_KEEP", "ROCKSTCHE_RR_RAW_SPECMV",
            "ROCKSTCHE_RR_RAW_WORDS", "ROCKSTCHE_RR_RAW_FAULT",
            "ROCKSTCHE_RR_FRESH_FRAMES", "ROCKSTCHE_PSO_BIND_TRACE_US", "ROCKSTCHE_PSO_PREBIND", "ROCKSTCHE_PSO_FIRST_BIND_LOCK",
            "ROCKSTCHE_UW_MAP", "ROCKSTCHE_FRAME_RATE", "ROCKSTCHE_FRAME_PACING", "ROCKSTCHE_FRAME_CATCH_UP", "ROCKSTCHE_FLIP_REBASE", "ROCKSTCHE_PRESENT_GATE", "ROCKSTCHE_PRESENT_MAX_INFLIGHT",
            "ROCKSTCHE_ANTI_LAG",
            "ROCKSTCHE_SL_PRELOAD", "ROCKSTCHE_SWAPCHAIN_BUFFERS", "ROCKSTCHE_MEM_LOG", "ROCKSTCHE_LOG_FILE",
            "ROCKSTCHE_TRANSITION_RUNS", "ROCKSTCHE_COALESCE_LIST_BARRIERS",
            "ROCKSTCHE_SHARPENING", "ROCKSTCHE_SHARPENER", "ROCKSTCHE_SHARPEN_RCAS_TILE",
            "ROCKSTCHE_DLSS_PATH", "ROCKSTCHE_FSR_PATH", "ROCKSTCHE_XESS_PATH",
            "ROCKSTCHE_DLSS_INT8_DIR", "ROCKSTCHE_STREAMLINE_DIR", "ROCKSTCHE_DUALSENSE",
            "ROCKSTCHE_STRIPED_SWEEP", "ROCKSTCHE_UPLOAD_TAILS",
            "ROCKSTCHE_CLEAN_EXIT", "ROCKSTCHE_CLEAN_EXIT_TIMEOUT_MS",
            "ROCKSTCHE_DISABLE_ECOQOS", "ROCKSTCHE_PROMOTED_STAGE_CACHE", "ROCKSTCHE_VIEW_CACHE_HOST_KEY",
            "ROCKSTCHE_HEAP_PASS_DEFER_WAIT", "ROCKSTCHE_ENTRY_BUSY_DIRECT", "ROCKSTCHE_HEAP_SCATTER", "ROCKSTCHE_HEAP_GAP",
            "ROCKSTCHE_COMPUTE_RUN",
            "ROCKSTCHE_WINE_STATIC_SAMPLER_ORDER", "ROCKSTCHE_WINE_RESERVED_PAGES",
            "ROCKSTCHE_PRELUDE_UPLOADS", "ROCKSTCHE_COPY_QUEUE_PARALLEL", "ROCKSTCHE_HEAP_DIRECT", "ROCKSTCHE_HEAP_DIRECT_SHARDED",
            "ROCKSTCHE_ASYNC_PRELUDE_SPLIT", "ROCKSTCHE_CARD_CLOCK",
            "ROCKSTCHE_DSTORAGE_ZLIB_RECLAIM",
            "ROCKSTCHE_DSTORAGE_STORE_ZLIB", "ROCKSTCHE_DSTORAGE_ZLIB_CAP_MB", "ROCKSTCHE_INFLATE", "ROCKSTCHE_DSTORAGE_CACHE_CHECK",
            "ROCKSTCHE_CARRY_STREAM_ISOLATE",
            "ROCKSTCHE_DEPTH_READ_STICKY",
            "ROCKSTCHE_STAGED_MEMO", "ROCKSTCHE_TRANSIENT_TABLE_CACHE", "ROCKSTCHE_BUNDLE_RECORD_CACHE", "ROCKSTCHE_DSP_SIMD", "ROCKSTCHE_COALESCE_MIXED_BARRIERS",
            "ROCKSTCHE_KIND_LOOKUP_GUARD",
            "ROCKSTCHE_TEXEVENT_THREADS", "ROCKSTCHE_XMA_SIMD",
            "ROCKSTCHE_STEREO_AUDIO", "ROCKSTCHE_SPATIAL_FRAMES", "ROCKSTCHE_SPATIAL_LATENCY_MS", "ROCKSTCHE_SPATIAL_BASS_DB",
            "ROCKSTCHE_SPATIAL_BASS_HZ", "ROCKSTCHE_SPATIAL_LFE_DB", "ROCKSTCHE_SPATIAL_GAIN_DB", "ROCKSTCHE_SPATIAL_LOG",
            "ROCKSTCHE_AUDIO_ASYNC", "ROCKSTCHE_AUDIO_PRIORITY", "ROCKSTCHE_XMA_HOLD_MS", "ROCKSTCHE_XMA_REFILL", "ROCKSTCHE_OPUS",
            "ROCKSTCHE_HAPTICS_GAIN_DB", "ROCKSTCHE_HAPTICS_LOG", "ROCKSTCHE_PAD_EFFECTS_LOG", "ROCKSTCHE_SDL_PATH",
            "ROCKSTCHE_SUBRENDER_LPT", "ROCKSTCHE_SUBRENDER_FAST_POP", "ROCKSTCHE_SUBRENDER_A2_FIRST",
            "ROCKSTCHE_SUBRENDER_BOOST_PRIORITY", "ROCKSTCHE_SUBRENDER_SKIP_YIELD", "ROCKSTCHE_SUBRENDER_DEFER_WAKE",
            "ROCKSTCHE_LPT_HOIST_DEP", "ROCKSTCHE_LPT_DYNAMIC_POP",
            "ROCKSTCHE_LIGHTING_SPLIT", "ROCKSTCHE_LIGHTING_SPLIT_3WAY", "ROCKSTCHE_LIGHTING_SPLIT_4WAY",
            "ROCKSTCHE_LIGHTING_3WAY_SYNC", "ROCKSTCHE_LIGHTING_A1_SYNC", "ROCKSTCHE_LIGHTING_BOOST", "ROCKSTCHE_LIGHTING_PROF",
            "ROCKSTCHE_P11_SPLIT", "ROCKSTCHE_RT_PHASE_BOOST",
            "ROCKSTCHE_SEND_AS_PREPARED", "ROCKSTCHE_SEND_AS_PREPARED_PARTS", "ROCKSTCHE_SEND_AS_PREPARED_MIN_WEIGHT",
            "ROCKSTCHE_SEND_AS_PREPARED_MAX_INFLIGHT",
            "ROCKSTCHE_SL_REFLEX_LIMIT", "ROCKSTCHE_SL_REFLEX_MARKERS_OPT", "ROCKSTCHE_SL_REFLEX_SLEEP",
            "ROCKSTCHE_D3D12_BG_MODE", "ROCKSTCHE_D3D12_DRED", "ROCKSTCHE_REFLEX_WITH_XEFG", "ROCKSTCHE_REFLEX_CPU_SLEEP",
        ] {
            let entries = with(key).unwrap_or_else(|| panic!("{key} invalidated the manifest"));
            assert_eq!(entries.get(&name(1)), Some(&name(2)));
        }
        for key in [
            "ROCKSTCHE_AUDIO_UNKNOWN", "ROCKSTCHE_XMA_UNKNOWN", "ROCKSTCHE_HAPTICS_UNKNOWN",
            "ROCKSTCHE_INPUT_SCRIPT_2", "ROCKSTCHE_DS_UNKNOWN", "ROCKSTCHE_MIP_BIAS", "ROCKSTCHE_SHADER_REPLACE", "ROCKSTCHE_DLSS_INT8",
            "ROCKSTCHE_MODS_DIR", "ROCKSTCHE_MODS_DIR_ONLY", "ROCKSTCHE_NO_MODS", "ROCKSTCHE_MNK",
            "ROCKSTCHE_CAPTURE_UNKNOWN", "ROCKSTCHE_CAPTURE_WORLD_UNKNOWN", "ROCKSTCHE_CAPTUREX",
            "ROCKSTCHE_REPLAY_UNKNOWN", "ROCKSTCHE_TABLE_REPLAY_UNKNOWN",
            "ROCKSTCHE_FSR_PATH_EXTRA", "ROCKSTCHE_STREAMLINE_DIR_EXTRA", "ROCKSTCHE_DUALSENSE_UNKNOWN",
            "ROCKSTCHE_MIXER_CADENCE_UNKNOWN", "ROCKSTCHE_PIPELINE_RECOVERY_UNKNOWN",
            "ROCKSTCHE_UW_MAP_UNKNOWN", "ROCKSTCHE_FG_SPIN_US_EXTRA", "ROCKSTCHE_FRAME_RATE_UNKNOWN", "ROCKSTCHE_FRAME_PACING_UNKNOWN", "ROCKSTCHE_PRESENT_GATE_UNKNOWN", "ROCKSTCHE_MEM_LOG_UNKNOWN",
            "ROCKSTCHE_SEND_AS_PREPARED_UNKNOWN",
            "ROCKSTCHE_MFG_UNLOCKER", "ROCKSTCHE_RT", "ROCKSTCHE_AMD_GLASS_PREPASS", "VKD3D_CONFIG",
        ] {
            assert!(with(key).is_none(), "{key} must stay in the identity");
        }
    }

    #[test]
    fn runtime_switches_preserve_blob_and_manifest_identity() {
        let base = parts();
        let bytes = encode(&base.identity(), vec![(name(1), name(2))]);
        for key in [
            "ROCKSTCHE_CACHE_GC", "ROCKSTCHE_CACHE_GC_GRACE_DAYS",
            "ROCKSTCHE_D3D12_DRED",
            "ROCKSTCHE_MESH_DRAIN",
            "ROCKSTCHE_DRIVER_CORES", "ROCKSTCHE_THROTTLE_NV_COMPILER",
            "ROCKSTCHE_TEXEVENTS_DEFER_BLOCKED",
            "ROCKSTCHE_TEXEVENTS_WAIT_LOG",
            "ROCKSTCHE_DSTORAGE_WORKERS", "ROCKSTCHE_INFLATE",
            "ROCKSTCHE_DSTORAGE_BARRIER_PRIO", "ROCKSTCHE_DSTORAGE_LAND_PROTECT",
            "ROCKSTCHE_DSTORAGE_TOPOLOGY_V2",
            "ROCKSTCHE_DSTORAGE_ZLIB_ROTATE",
            "ROCKSTCHE_FRAME_BATCH_POOL",
            "ROCKSTCHE_FRAME_BATCH_RECOVERY",
            "ROCKSTCHE_SNAPSHOT_WIPE", "ROCKSTCHE_SNAPSHOT_SCATTER",
            "ROCKSTCHE_INSTANCE_LIST_GUARD", "ROCKSTCHE_WINDOW_FENCE", "ROCKSTCHE_RECORD_POOL", "ROCKSTCHE_NR_DIRECT_LEGACY",
            "ROCKSTCHE_LIGHTING_SPLIT", "ROCKSTCHE_P11_SPLIT", "ROCKSTCHE_FRAME_CATCH_UP", "ROCKSTCHE_PSO_FIRST_BIND_LOCK",
            "ROCKSTCHE_DISPLAY", "ROCKSTCHE_WINDOW_MEMORY",
            "ROCKSTCHE_PANEL_POSITION", "ROCKSTCHE_MENU_SCALE", "ROCKSTCHE_OVERLAY_OPACITY",
            "ROCKSTCHE_FRAME_PACING", "ROCKSTCHE_PSO_ACTIVITY",
            "ROCKSTCHE_FRAME_WAITABLE_TIMER", "ROCKSTCHE_PRESENT_GATE",
            "ROCKSTCHE_FRAME_FLIP_CAP_ONLY",
            "ROCKSTCHE_SAFECOPY_COMPACT",
            "ROCKSTCHE_DESCRIPTOR_SINGLE_PASS",
            "ROCKSTCHE_DESC_READ_YIELD",
            "ROCKSTCHE_TRANSIENT_SKIP_RETIRED",
            "ROCKSTCHE_DESCRIPTOR_COARSE_STRIPES",
            "ROCKSTCHE_TRANSIENT_KEEP_ON_STREAM",
            "ROCKSTCHE_STAND_PREFETCH",
            "ROCKSTCHE_PROMOTED_CONTENT_REPLAY",
            "ROCKSTCHE_SUBRENDER_WAVE_BOOST",
            "ROCKSTCHE_SUBRENDER_TARGETED_WAKE",
            "ROCKSTCHE_SUBRENDER_LATE_PRODUCER",
            "ROCKSTCHE_DLSS_JITTER_32",
        ] {
            assert!(RUNTIME_ONLY.contains(&key), "{key}");
            for spelling in [key.to_owned(), key.replace("ROCKSTCHE_", "Rockstche_")] {
                assert!(!affects_blobs(OsStr::new(&spelling)));
                assert!(affects_blobs(OsStr::new(&format!("{spelling}_EXTRA"))));
                for value in ["0", "off", "false", "no", "1"] {
                    let mut changed = base.clone();
                    changed.env.extend(blob_env([(OsString::from(&spelling), OsString::from(value))].into_iter()));
                    assert_eq!(base.identity(), changed.identity());
                    assert_eq!(decode(&bytes, &changed.identity()).unwrap().get(&name(1)), Some(&name(2)));
                }
            }
        }
        assert!(affects_blobs(OsStr::new("ROCKSTCHE_MFG_UNLOCKER")));
    }

    #[test]
    fn list_scheduling_switches_preserve_blob_and_manifest_identity() {
        let base = parts();
        let bytes = encode(&base.identity(), vec![(name(1), name(2))]);
        for key in [
            "ROCKSTCHE_THIN_CAP_16T",
            "ROCKSTCHE_STREAM_SCORE",
            "ROCKSTCHE_DSTORAGE_SHIELD",
            "ROCKSTCHE_STREAM_SPEED_RULE",
            "ROCKSTCHE_THIN_ADAPTIVE_SHED",
            "ROCKSTCHE_THIN_TAIL_BOOST",
            "ROCKSTCHE_THIN_PRIORITY_HOLD", "ROCKSTCHE_THIN_SPIN_US", "ROCKSTCHE_THIN_BACKGROUND_MAX",
            "ROCKSTCHE_THIN_BACKGROUND_PHASE", "ROCKSTCHE_THIN_EARLY_LARGE", "ROCKSTCHE_SUBMIT_AHEAD_TRANSLATE",
        ] {
            assert!(RUNTIME_ONLY.contains(&key));
            assert!(!affects_blobs(OsStr::new(key)));
            assert!(affects_blobs(OsStr::new(&format!("{key}_EXTRA"))));
            for value in ["0", "off", "false", "no", "1", "4", "50", "title", "soft", "force"] {
                let mut changed = base.clone();
                changed.env.extend(blob_env([(OsString::from(key), OsString::from(value))].into_iter()));
                assert_eq!(base.identity(), changed.identity());
                assert_eq!(decode(&bytes, &changed.identity()).unwrap().get(&name(1)), Some(&name(2)));
            }
        }
    }

    #[test]
    fn nonrt_vram_switches_preserve_blob_and_manifest_identity() {
        let base = parts();
        let bytes = encode(&base.identity(), vec![(name(1), name(2))]);
        for key in [
            "ROCKSTCHE_PLACE_MOVE", "ROCKSTCHE_COPY_ADMIT_RESERVE_MB", "ROCKSTCHE_COPY_SLAB_BUDGET", "ROCKSTCHE_COPY_SLAB_BINS", "ROCKSTCHE_COPY_SLAB_REUSE",
            "ROCKSTCHE_BIND_SPARE_TRIM", "ROCKSTCHE_IDLE_INDIRECT_CAP_MB",
            "ROCKSTCHE_ASYNC_CLOSE", "ROCKSTCHE_CBV_SCRATCH_REUSE", "ROCKSTCHE_SECONDARY_MIP_BIAS", "ROCKSTCHE_ANISO_16", "ROCKSTCHE_FULL_REFLECTIONS",
        ] {
            assert!(affects_blobs(OsStr::new(&format!("{key}_EXTRA"))));
            for spelling in [key.to_owned(), key.to_ascii_lowercase()] {
                assert!(!affects_blobs(OsStr::new(&spelling)));
                for value in ["0", "1", "auto", "dry", "16", "768", "sharp", "soft", "off"] {
                    let mut changed = base.clone();
                    changed.env.extend(blob_env([(OsString::from(&spelling), OsString::from(value))].into_iter()));
                    assert_eq!(base.identity(), changed.identity());
                    assert_eq!(decode(&bytes, &changed.identity()).unwrap().get(&name(1)), Some(&name(2)));
                }
            }
        }
    }

    #[test]
    fn rt_memory_settings_preserve_blob_and_manifest_identity() {
        let base = parts();
        let bytes = encode(&base.identity(), vec![(name(1), name(2))]);
        for key in [
            "ROCKSTCHE_RT_COMPACT_PREBUILT", "ROCKSTCHE_RT_COMPACT_MOST", "ROCKSTCHE_RT_SLAB_HEAPS", "ROCKSTCHE_RT_FULL_TLAS",
            "ROCKSTCHE_RT_ORDER_POSITION_COPIES", "ROCKSTCHE_RT_MAX_BATCH", "ROCKSTCHE_RT_STAGE_POST_BUILD",
        ] {
            assert!(!affects_blobs(OsStr::new(key)));
            for value in ["0", "1", "256"] {
                let mut changed = base.clone();
                changed.env.extend(blob_env([(OsString::from(key), OsString::from(value))].into_iter()));
                assert_eq!(base.identity(), changed.identity());
                assert_eq!(decode(&bytes, &changed.identity()).unwrap().get(&name(1)), Some(&name(2)));
            }
        }
    }

    /// The same copies on one queue or the other (`all` included), and
    /// whether the host's copy queue is taken to run beside its graphics
    /// queue: neither changes a shader or a pipeline.
    #[test]
    fn prelude_uploads_switch_preserves_blob_and_manifest_identity() {
        let base = parts();
        let bytes = encode(&base.identity(), vec![(name(1), name(2))]);
        for (key, values) in
            [("ROCKSTCHE_PRELUDE_UPLOADS", ["0", "1", "off", "on", "all"]), ("ROCKSTCHE_COPY_QUEUE_PARALLEL", ["0", "1", "", "x", "all"])]
        {
            assert!(RUNTIME_ONLY.contains(&key), "{key}");
            assert!(affects_blobs(OsStr::new(&format!("{key}_EXTRA"))), "{key}");
            for spelling in [key.to_owned(), key.to_ascii_lowercase()] {
                assert!(!affects_blobs(OsStr::new(&spelling)), "{spelling}");
                for value in values {
                    let mut changed = base.clone();
                    changed.env.extend(blob_env([(OsString::from(&spelling), OsString::from(value))].into_iter()));
                    assert_eq!(base.identity(), changed.identity(), "{spelling}={value}");
                    assert_eq!(decode(&bytes, &changed.identity()).unwrap().get(&name(1)), Some(&name(2)));
                }
            }
        }
    }

    /// Title recordings that share host lists record the same commands with the
    /// same shaders and pipelines: the switch and its sizes leave every blob's
    /// name and the manifest's identity alone, so turning it on or off is no
    /// cold start.
    #[test]
    fn carrier_switches_preserve_blob_and_manifest_identity() {
        let base = parts();
        let bytes = encode(&base.identity(), vec![(name(1), name(2))]);
        for (key, values) in [
            ("ROCKSTCHE_CARRIERS", ["0", "1", "off", "on"]),
            ("ROCKSTCHE_CARRIER_SMALL_WORDS", ["0", "256", "384", "512"]),
            ("ROCKSTCHE_CARRIER_MAX_WORDS", ["384", "4096", "8192", "65536"]),
            ("ROCKSTCHE_CARRIER_MAX_SEGMENTS", ["1", "8", "32", "64"]),
            ("ROCKSTCHE_CARRIER_RUN_WORDS", ["1", "768", "1536", "4096"]),
        ] {
            assert!(RUNTIME_ONLY.contains(&key), "{key}");
            // (Only the names listed: another that begins the same is not excused.)
            assert!(affects_blobs(OsStr::new(&format!("{key}_EXTRA"))), "{key}");
            for spelling in [key.to_owned(), key.to_ascii_lowercase()] {
                assert!(!affects_blobs(OsStr::new(&spelling)), "{spelling}");
                for value in values {
                    let mut changed = base.clone();
                    changed.env.extend(blob_env([(OsString::from(&spelling), OsString::from(value))].into_iter()));
                    assert_eq!(base.identity(), changed.identity(), "{spelling}={value}");
                    assert_eq!(decode(&bytes, &changed.identity()).unwrap().get(&name(1)), Some(&name(2)));
                }
            }
        }
    }

    #[test]
    fn heap_direct_sharded_switch_preserves_blob_and_manifest_identity() {
        let key = "ROCKSTCHE_HEAP_DIRECT_SHARDED";
        assert!(RUNTIME_ONLY.contains(&key));
        assert!(!affects_blobs(OsStr::new(key)));
        assert!(affects_blobs(OsStr::new("ROCKSTCHE_HEAP_DIRECT_SHARDED_EXTRA")));
        let base = parts();
        for value in ["0", "1", "off"] {
            let mut changed = base.clone();
            changed.env.extend(blob_env([(OsString::from(key), OsString::from(value))].into_iter()));
            assert_eq!(base.identity(), changed.identity());
        }
    }

    /// Which thread copies title bytes when, and whether a cache write-back
    /// runs: the same bytes reach the same buffers, and no shader or
    /// pipeline follows from any of them.
    #[test]
    fn title_copy_switches_preserve_blob_and_manifest_identity() {
        let base = parts();
        let bytes = encode(&base.identity(), vec![(name(1), name(2))]);
        for key in
            ["ROCKSTCHE_SKIP_TITLE_CLWB", "ROCKSTCHE_UNLOCK_COPY_OFFLOCK", "ROCKSTCHE_UNLOCK_SKIP_UNCHANGED", "ROCKSTCHE_PIECES_READ_IN_PLACE"]
        {
            assert!(RUNTIME_ONLY.contains(&key), "{key}");
            // (Only the names listed: another that begins the same is not excused.)
            assert!(affects_blobs(OsStr::new(&format!("{key}_EXTRA"))), "{key}");
            for spelling in [key.to_owned(), key.to_ascii_lowercase()] {
                assert!(!affects_blobs(OsStr::new(&spelling)), "{spelling}");
                for value in ["0", "1", "off", "on", ""] {
                    let mut changed = base.clone();
                    changed.env.extend(blob_env([(OsString::from(&spelling), OsString::from(value))].into_iter()));
                    assert_eq!(base.identity(), changed.identity(), "{spelling}={value}");
                    assert_eq!(decode(&bytes, &changed.identity()).unwrap().get(&name(1)), Some(&name(2)));
                }
            }
        }
    }

    #[test]
    fn stream_keep_commit_switch_preserves_blob_and_manifest_identity() {
        let key = "ROCKSTCHE_STREAM_KEEP_COMMIT";
        let base = parts();
        let bytes = encode(&base.identity(), vec![(name(1), name(2))]);
        assert!(RUNTIME_ONLY.contains(&key));
        assert!(affects_blobs(OsStr::new(&format!("{key}_EXTRA"))));
        for spelling in [key.to_owned(), key.to_ascii_lowercase()] {
            assert!(!affects_blobs(OsStr::new(&spelling)), "{spelling}");
            for value in ["0", "1", "off"] {
                let mut changed = base.clone();
                changed.env.extend(blob_env([(OsString::from(&spelling), OsString::from(value))].into_iter()));
                assert_eq!(base.identity(), changed.identity(), "{spelling}={value}");
                assert_eq!(decode(&bytes, &changed.identity()).unwrap().get(&name(1)), Some(&name(2)));
            }
        }
    }

    #[test]
    fn controller_switches_preserve_blob_and_manifest_identity() {
        let base = parts();
        let bytes = encode(&base.identity(), vec![(name(1), name(2))]);
        for key in [
            "ROCKSTCHE_PROMPTS_LIVE_SYMBOLS", "ROCKSTCHE_DS_SPEAKER", "ROCKSTCHE_DS_SPEAKER_GAIN_DB", "ROCKSTCHE_DS_BT_HAPTICS",
            "ROCKSTCHE_DS_BT_BUFFER", "ROCKSTCHE_DS_LINK", "ROCKSTCHE_DS_GAME_AUDIO",
        ] {
            assert!(RUNTIME_ONLY.contains(&key), "{key}");
            assert!(affects_blobs(OsStr::new(&format!("{key}_EXTRA"))), "{key}_EXTRA");
            for value in ["0", "1", "both", "bluetooth", "-6"] {
                let mut changed = base.clone();
                changed.env.extend(blob_env([(OsString::from(key), OsString::from(value))].into_iter()));
                assert_eq!(base.identity(), changed.identity(), "{key}={value}");
                assert_eq!(decode(&bytes, &changed.identity()).unwrap().get(&name(1)), Some(&name(2)));
            }
        }
    }

    #[test]
    fn view_age_and_rtas_copy_barrier_preserve_the_warm_manifest() {
        for name in ["ROCKSTCHE_VIEW_AGE", "ROCKSTCHE_RTAS_COPY_BARRIER", "ROCKSTCHE_HOLD_FREED"] {
            assert!(RUNTIME_ONLY.contains(&name));
            assert!(!affects_blobs(OsStr::new(name)));
        }
    }

    #[test]
    fn hit_record_ends_switch_preserves_blob_and_manifest_identity() {
        let key = "ROCKSTCHE_HIT_RECORD_ENDS";
        let base = parts();
        let bytes = encode(&base.identity(), vec![(name(1), name(2))]);
        assert!(RUNTIME_ONLY.contains(&key));
        assert!(affects_blobs(OsStr::new(&format!("{key}_EXTRA"))));
        for spelling in [key.to_owned(), key.to_ascii_lowercase()] {
            assert!(!affects_blobs(OsStr::new(&spelling)), "{spelling}");
            for value in ["0", "1", "off", "on", ""] {
                let mut changed = base.clone();
                changed.env.extend(blob_env([(OsString::from(&spelling), OsString::from(value))].into_iter()));
                assert_eq!(base.identity(), changed.identity(), "{spelling}={value}");
                assert_eq!(decode(&bytes, &changed.identity()).unwrap().get(&name(1)), Some(&name(2)));
            }
        }
    }

    #[test]
    fn swap_chain_submission_rt_and_turn_switches_preserve_the_warm_manifest() {
        let base = parts();
        let bytes = encode(&base.identity(), vec![(name(1), name(2))]);
        for key in ["ROCKSTCHE_SL_BUFFERS", "ROCKSTCHE_COALESCE_SENDS", "ROCKSTCHE_DROP_UNBUILT_RT", "ROCKSTCHE_TURN_LIMIT"] {
            assert!(RUNTIME_ONLY.contains(&key), "{key}");
            assert!(affects_blobs(OsStr::new(&format!("{key}_EXTRA"))), "{key}_EXTRA");
            for spelling in [key.to_owned(), key.to_ascii_lowercase()] {
                assert!(!affects_blobs(OsStr::new(&spelling)), "{spelling}");
                for value in ["0", "1", "3", "off"] {
                    let mut changed = base.clone();
                    changed.env.extend(blob_env([(OsString::from(&spelling), OsString::from(value))].into_iter()));
                    assert_eq!(base.identity(), changed.identity(), "{spelling}={value}");
                    assert_eq!(decode(&bytes, &changed.identity()).unwrap().get(&name(1)), Some(&name(2)));
                }
            }
        }
    }

    #[test]
    fn worker_counts_preserve_the_warm_manifest() {
        // A warm start adds workers unless one of the first three asks for a
        // count. Asking must not itself make the next start a cold one.
        for name in [
            "ROCKSTCHE_PIPELINE_WORKERS", "ROCKSTCHE_PRELOAD_THREADS", "ROCKSTCHE_PRELOAD_CPU",
            "ROCKSTCHE_IN_WORLD_PIPELINE_WORKERS", "ROCKSTCHE_PIPELINE_RECOVERY",
        ] {
            assert!(!affects_blobs(OsStr::new(name)), "{name}");
        }
    }

    #[test]
    fn inline_compute_only_changes_warm_identity_when_enabled() {
        for name in ["ROCKSTCHE_INLINE_COMPUTE_V2", "ROCKSTCHE_INLINE_GRAPHICS_BIND"] {
            let env = |v: &str| blob_env([(OsString::from(name), OsString::from(v))].into_iter());
            assert!(env("0").is_empty() && env("off").is_empty());
            assert_eq!(env("1").len(), 1);
        }
        let env = |v: &str| blob_env([(OsString::from("ROCKSTCHE_INLINE_COMPUTE_BIND"), OsString::from(v))].into_iter());
        assert!(env("0").is_empty());
        assert!(env("off").is_empty());
        assert_ne!(env("1"), env("0"));
        assert!(!RUNTIME_ONLY.contains(&"ROCKSTCHE_INLINE_COMPUTE_BIND"));
    }

    #[test]
    fn runtime_knobs_never_name_a_description_input() {
        let inputs = rockstche_shader::SWITCHES
            .iter()
            .chain(rockstche_shader::emit::key::LATER_SWITCHES)
            .copied()
            .filter(|&name| name != "ROCKSTCHE_AMD_FAST_FP")
            .chain(["ROCKSTCHE_SHADER_REPLACE", "ROCKSTCHE_PIPELINE_BLOBS"]);
        for input in inputs {
            assert!(affects_blobs(OsStr::new(input)), "{input} is left out of the identity");
            assert!(!RUNTIME_ONLY.contains(&input), "{input} is listed as runtime-only");
        }
        for knob in RUNTIME_ONLY {
            assert!(!affects_blobs(OsStr::new(knob)), "{knob}");
        }
    }

    fn name(n: u8) -> [u8; 16] {
        [n; 16]
    }

    fn fixture(label: &str) -> io::Result<PathBuf> {
        let nonce = std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("rockstche-manifest-{label}-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&dir)?;
        Ok(dir)
    }

    #[test]
    fn shared_blob_directory_keeps_both_identities_across_a_b_a() -> io::Result<()> {
        let dir = fixture("shared")?;
        let identity = |mods: &str| {
            let mut p = parts();
            p.env = blob_env([(OsString::from("ROCKSTCHE_MODS_DIR"), OsString::from(mods))].into_iter());
            p.identity()
        };
        let a = identity("mods/a");
        let b = identity("mods/b");
        assert_ne!(a, b);
        for (id, blob) in [(a, name(2)), (b, name(3))] {
            let (loaded, _) = load_from(&dir, id, Mode::On);
            assert!(state(&loaded).entries.is_empty());
            assert!(flush_loaded(&loaded).is_none());
            *state(&loaded) = State { entries: Entries::from([(name(1), blob)]), dirty: true };
            assert_eq!(flush_loaded(&loaded).unwrap()?, 1);
        }
        for (id, blob) in [(a, name(2)), (b, name(3))] {
            let (loaded, _) = load_from(&dir, id, Mode::On);
            let listed = state(&loaded).entries.get(&name(1)).copied();
            assert_eq!(listed, Some(blob));
            assert_eq!(warm_decision(loaded.mode, true, listed.is_some(), false), Warm::Normal);
            assert_eq!(warm_decision(loaded.mode, true, listed.is_some(), true), Warm::Skip);
            assert!(flush_loaded(&loaded).is_none());
        }
        assert_eq!(std::fs::read_dir(&dir)?.count(), 2);
        std::fs::remove_dir_all(dir)
    }

    #[test]
    fn v1_is_never_imported_or_overwritten_even_when_publication_retries() -> io::Result<()> {
        let dir = fixture("rollback")?;
        let identity = parts().identity();
        let hex = blake3::Hash::from_bytes(identity).to_hex();
        let v1_paths = [dir.join("warm-manifest-v1.bin"), dir.join(format!("warm-manifest-v1-{hex}.bin"))];
        let mut v1 = b"VICMAN01".to_vec();
        v1.extend_from_slice(&identity);
        v1.extend_from_slice(&name(1));
        v1.extend_from_slice(&name(2));
        for path in &v1_paths {
            std::fs::write(path, &v1)?;
        }

        let (loaded, found) = load_from(&dir, identity, Mode::Verify);
        assert_eq!(found, "none");
        assert_eq!(loaded.path, dir.join(format!("warm-manifest-v2-{hex}.bin")));
        assert!(state(&loaded).entries.is_empty());
        assert!(flush_loaded(&loaded).is_none());
        *state(&loaded) = State { entries: Entries::from([(name(1), name(3))]), dirty: true };
        // Block the final rename after the temporary file was written.
        std::fs::create_dir(&loaded.path)?;
        assert!(flush_loaded(&loaded).unwrap().is_err());
        assert!(state(&loaded).dirty);
        assert_eq!(std::fs::read_dir(&dir)?.count(), 3);
        std::fs::remove_dir(&loaded.path)?;
        assert_eq!(flush_loaded(&loaded).unwrap()?, 1);
        let bytes = encode(&identity, vec![(name(1), name(3))]);
        for _ in 0..2 {
            let (again, found) = load_from(&dir, identity, Mode::On);
            assert_eq!(found, "current");
            assert_eq!(state(&again).entries.get(&name(1)), Some(&name(3)));
            assert!(flush_loaded(&again).is_none());
            assert_eq!(std::fs::read(&loaded.path)?, bytes);
        }
        for path in v1_paths {
            assert_eq!(std::fs::read(path)?, v1);
        }
        std::fs::remove_dir_all(dir)
    }

    #[test]
    fn damaged_manifest_rebuilds_from_new_descriptions_only() -> io::Result<()> {
        let dir = fixture("recovery")?;
        let id = parts().identity();
        let path = manifest_path(&dir, &id);
        std::fs::create_dir(&path)?;
        let (unreadable, _) = load_from(&dir, id, Mode::On);
        assert!(state(&unreadable).entries.is_empty());
        assert!(flush_loaded(&unreadable).is_none());
        std::fs::remove_dir(&path)?;
        let mut damaged = encode(&id, vec![(name(1), name(2)), (name(5), name(6))]);
        let mut truncated = damaged.clone();
        truncated.drain(HEADER + RECORD..HEADER + 2 * RECORD);
        damaged[HEADER + RECORD + 16] ^= 1;
        for bytes in [damaged, truncated, vec![0; HEADER - 1], encode(&[8; IDENTITY], vec![(name(1), name(3))])] {
            std::fs::write(&path, bytes)?;
            let (loaded, found) = load_from(&dir, id, Mode::On);
            assert_eq!(found, "invalid manifest");
            assert!(state(&loaded).entries.is_empty());
            let listed = state(&loaded).entries.contains_key(&name(1));
            assert_eq!(warm_decision(loaded.mode, true, listed, true), Warm::Normal);
            assert!(flush_loaded(&loaded).is_none());
            *state(&loaded) = State { entries: Entries::from([(name(1), name(4))]), dirty: true };
            assert_eq!(flush_loaded(&loaded).unwrap()?, 1);
            let (recovered, _) = load_from(&dir, id, Mode::On);
            assert_eq!(state(&recovered).entries, Entries::from([(name(1), name(4))]));
            assert!(flush_loaded(&recovered).is_none());
        }
        std::fs::remove_dir_all(dir)
    }

    #[test]
    fn publication_bounds_only_recognized_manifests() -> io::Result<()> {
        use std::time::{Duration, UNIX_EPOCH};
        let dir = fixture("retention")?;
        let old = |i: usize| manifest_path(&dir, &[i as u8; IDENTITY]);
        for i in 1..=KEEP_MANIFESTS + 1 {
            std::fs::write(old(i), encode(&[i as u8; IDENTITY], vec![]))?;
            let time = UNIX_EPOCH + Duration::from_secs(1_700_000_000 + i as u64 * 60);
            File::options().write(true).open(old(i))?.set_modified(time)?;
        }
        let hex = blake3::Hash::from_bytes([92; IDENTITY]).to_hex();
        let untouched = [
            dir.join("warm-manifest-v1.bin"),
            dir.join(format!("warm-manifest-v1-{hex}.bin")),
            old(90),
            old(91).with_extension("123.tmp"),
        ];
        for path in &untouched {
            std::fs::write(path, encode(&[92; IDENTITY], vec![]))?;
            File::options().write(true).open(path)?.set_modified(UNIX_EPOCH + Duration::from_secs(1_600_000_000))?;
        }
        std::fs::create_dir(old(93))?;
        // The oldest file is still in use, without any new entries to save.
        let (warm, found) = load_from(&dir, [1; IDENTITY], Mode::On);
        assert_eq!(found, "current");
        assert!(flush_loaded(&warm).is_none());
        let (loaded, _) = load_from(&dir, [99; IDENTITY], Mode::On);
        state(&loaded).dirty = true;
        assert_eq!(flush_loaded(&loaded).unwrap()?, 0);
        assert!(loaded.path.is_file());
        for i in 1..=KEEP_MANIFESTS + 1 {
            assert_eq!(old(i).is_file(), i == 1 || i > 3, "file {i}");
        }
        assert!(old(93).is_dir());
        assert!(untouched.iter().all(|path| path.is_file()));
        std::fs::remove_dir_all(dir)
    }

    #[test]
    fn manifest_only_checkpoint_retries_after_a_write_error() -> io::Result<()> {
        let nonce = std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("rockstche-checkpoint-{}-{nonce}", std::process::id()));
        let entries = Entries::from([(name(1), name(2))]);
        let (loaded, _) = load_from(&dir, [7; IDENTITY], Mode::On);
        *state(&loaded) = State { entries: entries.clone(), dirty: true };
        // A file in the directory's place forces a real failed write.
        std::fs::write(&dir, b"occupied")?;
        assert!(flush_loaded(&loaded).unwrap().is_err());
        assert!(state(&loaded).dirty);
        std::fs::remove_file(&dir)?;
        assert_eq!(flush_loaded(&loaded).unwrap()?, 1);
        assert_eq!(decode(&std::fs::read(&loaded.path)?, &loaded.identity), Some(entries));
        assert!(!state(&loaded).dirty);
        assert!(flush_loaded(&loaded).is_none());
        std::fs::remove_file(&loaded.path)?;
        std::fs::remove_dir(dir)
    }

    #[test]
    fn v2_round_trips_deterministically_and_replaces_the_whole_file() -> io::Result<()> {
        let identity = [7u8; IDENTITY];
        let entries = vec![(name(1), name(2)), (name(3), name(4)), (name(5), name(6))];
        let bytes = encode(&identity, entries.clone());
        assert_eq!(bytes.len(), HEADER + 3 * RECORD + blake3::OUT_LEN);
        let (body, digest) = bytes.split_at(HEADER + 3 * RECORD);
        assert_eq!(&body[..MAGIC.len()], b"VICMAN02");
        assert_eq!(digest, blake3::hash(body).as_bytes());
        let expected: Entries = entries.iter().copied().collect();
        assert_eq!(decode(&bytes, &identity), Some(expected));
        assert_eq!(bytes, encode(&identity, entries.iter().rev().copied().collect()));
        assert_eq!(decode(&bytes, &[8u8; IDENTITY]), None);
        let empty = encode(&identity, vec![]);
        assert_eq!(decode(&empty, &identity), Some(Entries::new()));

        let dir = fixture("replace")?;
        let path = manifest_path(&dir, &identity);
        write_whole(&path, &bytes)?;
        write_whole(&path, &empty)?;
        assert_eq!(std::fs::read(&path)?, empty);
        assert_eq!(std::fs::read_dir(&dir)?.count(), 1, "no temporary file left");
        std::fs::remove_dir_all(dir)
    }

    #[test]
    fn any_damaged_byte_truncation_or_suffix_rejects_the_whole_snapshot() {
        let id = parts().identity();
        let mut bytes = encode(&id, vec![(name(1), name(2)), (name(3), name(4))]);
        for i in 0..bytes.len() {
            assert!(decode(&bytes[..i], &id).is_none(), "truncated to {i} bytes");
            bytes[i] ^= 1;
            assert!(decode(&bytes, &id).is_none(), "flipped byte {i}");
            bytes[i] ^= 1;
        }
        for n in 1..=RECORD {
            bytes.push(9);
            assert!(decode(&bytes, &id).is_none(), "{n} extra bytes");
        }
    }

    #[test]
    fn even_a_matching_digest_requires_a_v2_header_and_whole_sorted_unique_records() {
        let id = parts().identity();
        let check_invalid = |mut body: Vec<u8>| {
            let digest = blake3::hash(&body);
            body.extend_from_slice(digest.as_bytes());
            assert!(decode(&body, &id).is_none());
        };
        let mut body = encode(&id, vec![(name(1), name(2)), (name(3), name(4))]);
        body.truncate(HEADER + 2 * RECORD);
        let mut v1 = body.clone();
        v1[..MAGIC.len()].copy_from_slice(b"VICMAN01");
        check_invalid(v1);
        let mut torn = body.clone();
        torn.pop();
        check_invalid(torn);
        body[HEADER..HEADER + 16].copy_from_slice(&name(3));
        check_invalid(body.clone());
        body[HEADER..HEADER + 16].copy_from_slice(&name(5));
        check_invalid(body);
    }

    #[test]
    fn only_32_hex_digit_keys_and_names_are_kept() {
        let key = "0123456789abcdef0123456789abcdef";
        let name = "fedcba9876543210fedcba9876543210";
        assert_eq!(hex16(key).map(|b| to_hex(&b)).as_deref(), Some(key));
        let mut entries = Entries::new();
        assert!(note_into(&mut entries, key, name));
        assert!(!note_into(&mut entries, key, name), "the same entry is no change");
        for bad in [
            "",
            "abc",
            "0123456789abcdef0123456789abcde",
            "0123456789abcdef0123456789abcdef0",
            "0123456789ABCDEF0123456789abcdef",
            "0123456789abcdef0123456789abcdeg",
        ] {
            assert_eq!(hex16(bad), None, "{bad:?}");
            assert!(!note_into(&mut entries, bad, name));
            assert!(!note_into(&mut entries, key, bad));
        }
        assert_eq!(entries.len(), 1);
    }

    #[test]
    fn a_name_of_this_runs_own_is_never_kept_and_drops_the_entry() {
        let key = "0123456789abcdef0123456789abcdef";
        let name = "fedcba9876543210fedcba9876543210";
        let later = "00112233445566778899aabbccddeeff";
        let mut entries = Entries::new();
        assert!(!described_into(&mut entries, key, Some(name), true));
        assert!(described_into(&mut entries, key, Some(name), false));
        assert!(!described_into(&mut entries, key, None, false));
        assert!(described_into(&mut entries, key, Some(later), true));
        assert!(entries.is_empty());
    }

    #[test]
    fn the_decision_passes_over_only_a_listed_blob_only_pipeline_on_disk() {
        for mode in [Mode::Off, Mode::On, Mode::Verify] {
            for warming in [false, true] {
                for listed in [false, true] {
                    for on_disk in [false, true] {
                        let expected = match (mode, warming && listed && on_disk) {
                            (Mode::On, true) => Warm::Skip,
                            (Mode::Verify, true) => Warm::Verify,
                            _ => Warm::Normal,
                        };
                        assert_eq!(warm_decision(mode, warming, listed, on_disk), expected);
                    }
                }
            }
        }
    }

    #[test]
    fn the_switch_reads_off_verify_and_on() {
        let mode = |value: Option<&str>| parse_mode(value.map(OsStr::new));
        for off in ["0", "off", "OFF", " false ", "no", "No", "0\r"] {
            assert_eq!(mode(Some(off)), Mode::Off, "{off:?}");
        }
        assert_eq!(mode(Some("verify")), Mode::Verify);
        assert_eq!(mode(Some(" Verify")), Mode::Verify);
        for on in [None, Some("1"), Some(""), Some(" "), Some("on"), Some("TRUE"), Some("yes")] {
            assert_eq!(mode(on), Mode::On, "{on:?}");
        }
        for bogus in ["2", "disabled", "verify-all", "\"0\""] {
            assert_eq!(mode(Some(bogus)), Mode::On, "{bogus:?}");
        }
    }
}
