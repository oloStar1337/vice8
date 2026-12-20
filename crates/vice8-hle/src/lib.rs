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
pub mod joinwake;
pub mod modules;
pub mod mousehook;
pub mod natives;
pub mod inputnames;
pub mod population;
mod registry;
pub mod rainrange;
pub mod runtime;
pub mod mapmouse;
pub mod settings;
pub mod vehicle;

pub use host::HostPolicy;
pub use registry::{HleExport, HleModule, registry};
pub use vice8_gpu::bvh;
pub use vice8_gpu::fence::wait_for_change;
pub use vice8_gpu::cardmem;
pub use vice8_gpu::sysreport;
pub use vice8_gpu::cardzones;
pub use vice8_gpu::dlss;
pub use vice8_gpu::dlssfg;
pub use vice8_gpu::rr;
pub use vice8_gpu::ffx;
pub use vice8_gpu::fsr;
pub use vice8_gpu::xess;
pub use vice8_gpu::xefg;
pub use vice8_gpu::sharpen;
pub use vice8_gpu::console;
pub use vice8_gpu::copyback;
pub use vice8_gpu::descriptor::translate_as_host;
pub use vice8_gpu::reflex;
pub use vice8_gpu::antilag;
pub use vice8_gpu::nvprofile;
pub use modules::xmem::alias_pool_pages;
pub use vice8_gpu::title_wc_heap;
pub use vice8_gpu::wcdemand;
pub use vice8_gpu::descriptor::view_slot_freed;
pub use vice8_gpu::descriptor::view_slot_freeing;
pub use vice8_gpu::heapfeed;
pub use vice8_gpu::mips;
pub use vice8_gpu::slotfree;
#[cfg(feature = "diagnostics")]
pub use vice8_gpu::tableslots;
pub use vice8_gpu::rootsize;
pub use vice8_gpu::pager;
pub use vice8_gpu::pieces;
pub use vice8_gpu::streamed;
pub use vice8_gpu::tablefill;
pub use vice8_gpu::list::thin_drain;
pub use vice8_gpu::texevents;
pub use vice8_gpu::fence::wait_on_address;
pub use vice8_gpu::wcheap;

use vice8_loader::{ImportResolver, Provenance, Resolution};
use vice8_pe::ImportSymbol;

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
