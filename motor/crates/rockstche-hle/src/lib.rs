//! Our implementation of the Xbox system API surface.
//!
//! A title imports from three kinds of DLLs, and each gets its own policy:
//!
//! | kind | examples | handled by |
//! |------|----------|------------|
//! | Windows API sets the console shares with PC | `api-ms-win-core-synch-*`, `ws2_32.dll` | host pass-through, overridden here where console behaviour differs (paths, memory) |
//! | console-only system APIs | `xgameruntime.dll`, `xmem.dll`, `d3d12_xs.dll` | implemented here, in [`modules`] |
//! | anything else | | an unimplemented-import stub from the loader |
//!
//! Resolution order for every import: an implementation in [`modules`],
//! then the host if [`HostPolicy`] allows that DLL, then `Missing`.

/// Asserts a struct's size and field offsets against the Xbox console ABI.
#[cfg(test)]
macro_rules! assert_layout {
    ($t:ty, $size:expr, { $($field:ident: $offset:expr),* $(,)? }) => {{
        assert_eq!(::core::mem::size_of::<$t>(), $size, "size of {}", stringify!($t));
        $(
            assert_eq!(
                ::core::mem::offset_of!($t, $field),
                $offset,
                "{}.{}",
                stringify!($t),
                stringify!($field)
            );
        )*
    }};
}

pub mod firstperson;
mod host;
pub mod modules;
pub mod mousehook;
pub mod population;
mod registry;
pub mod rainrange;
pub mod runtime;
pub mod settings;

pub use host::HostPolicy;
pub use registry::{HleExport, HleModule, registry};
pub use rockstche_gpu::bvh;
pub use rockstche_gpu::cardmem;
pub use rockstche_gpu::cardzones;
pub use rockstche_gpu::dlss;
pub use rockstche_gpu::dlssfg;
pub use rockstche_gpu::ffx;
pub use rockstche_gpu::fsr;
pub use rockstche_gpu::xess;
pub use rockstche_gpu::sharpen;
pub use rockstche_gpu::console;
pub use rockstche_gpu::copyback;
pub use rockstche_gpu::descriptor::translate_as_host;
pub use rockstche_gpu::reflex;
pub use rockstche_gpu::antilag;
pub use modules::xmem::alias_pool_pages;
pub use rockstche_gpu::title_wc_heap;
pub use rockstche_gpu::wcdemand;
pub use rockstche_gpu::descriptor::view_slot_freed;
pub use rockstche_gpu::descriptor::view_slot_freeing;
pub use rockstche_gpu::heapfeed;
pub use rockstche_gpu::mips;
pub use rockstche_gpu::slotfree;
#[cfg(feature = "diagnostics")]
pub use rockstche_gpu::tableslots;
pub use rockstche_gpu::rootsize;
pub use rockstche_gpu::pager;
pub use rockstche_gpu::pieces;
pub use rockstche_gpu::streamed;
pub use rockstche_gpu::tablefill;
pub use rockstche_gpu::list::thin_drain;
pub use rockstche_gpu::texevents;
pub use rockstche_gpu::wcheap;

use rockstche_loader::{ImportResolver, Provenance, Resolution};
use rockstche_pe::ImportSymbol;

/// Resolves a title's imports against our runtime and the host.
#[derive(Debug, Default)]
pub struct HleResolver {
    pub host: HostPolicy,
}

impl HleResolver {
    pub fn new(host: HostPolicy) -> Self {
        HleResolver { host }
    }

    /// Where an import would come from, without binding anything.
    pub fn classify(&self, dll: &str, symbol: &ImportSymbol) -> Option<Provenance> {
        match self.resolve(dll, symbol) {
            Resolution::Found { provenance, .. } => Some(provenance),
            Resolution::Missing => None,
        }
    }
}

impl ImportResolver for HleResolver {
    fn resolve(&self, dll: &str, symbol: &ImportSymbol) -> Resolution {
        // Ordinal imports look up `#n`.
        if let Some(address) = registry::lookup(dll, &symbol.to_string()) {
            return Resolution::Found {
                address,
                provenance: Provenance::Hle,
            };
        }
        match self.host.resolve(dll, symbol) {
            Some(address) => Resolution::Found {
                address,
                provenance: Provenance::Host,
            },
            None => Resolution::Missing,
        }
    }
}
