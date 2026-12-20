//! Residency priorities of the card memory the layer makes.
//!
//! Past its budget, the system moves allocations of the process out of the
//! card's memory into the PC's, and the card then reads them over the bus.
//! Without a priority the system has no way to tell a render target the
//! next pass writes from a streamed texture no draw has read for a minute,
//! and it may move either. `ID3D12Device1::SetResidencyPriority` tells it
//! which to keep: the system moves allocations of lower priority first.
//!
//! What every frame reads or writes is given [`HIGH`]: the alias pool's
//! heaps (render targets and the textures of the title's passes), the
//! title's texture objects, the fed graphics heap, binding's scratch and
//! tables, and what frame generation and sharpening make. Everything else
//! (streamed textures, geometry, host copies of title memory, ray tracing)
//! keeps the default, normal. Diagnostics' memory is given low priority.
//! A priority is set once, where the object is counted
//! (`crate::hostmem::committed`, `crate::hostmem::heap`), and only for
//! objects in the card's memory: objects that own their memory (heaps and
//! committed resources), never placed resources.
//!
//! Only the order of demotion changes: nothing is made, dropped or kept
//! that would not be otherwise, and a priority changes nothing while the
//! process is within its budget. The textures D3D12 Memory Allocator places
//! (`crate::texheap`) are not counted here and keep the default.
//!
//! `VICE8_RESIDENCY_PRIORITY=0` (or `off`) sets none, as before.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use crate::hostmem::{Place, Pool};

/// The priority of what every frame uses. Above it the system's
/// documentation advises against (`MAXIMUM` is not guaranteed).
const HIGH: D3D12_RESIDENCY_PRIORITY = D3D12_RESIDENCY_PRIORITY_HIGH;
/// The priority of memory the game can do without (diagnostics, upload/readback staging).
const LOW: D3D12_RESIDENCY_PRIORITY = D3D12_RESIDENCY_PRIORITY_LOW;

/// The priority of `pool`'s memory, or `None` for the default (normal, no call).
pub(crate) fn of(pool: Pool) -> Option<D3D12_RESIDENCY_PRIORITY> {
    match pool {
        Pool::AliasPool | Pool::Textures | Pool::FedHeap | Pool::Bind | Pool::FrameGen | Pool::Sharpen => Some(HIGH),
        Pool::Upload | Pool::ReadBack | Pool::Diagnostics => Some(LOW),
        Pool::Streamed
        | Pool::RayReconstruction
        | Pool::Copies
        | Pool::Geometry
        | Pool::RayTracing => None,
    }
}

/// Whether priorities are set (`VICE8_RESIDENCY_PRIORITY`).
fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    crate::perf_flags::env_bool(&ON, "VICE8_RESIDENCY_PRIORITY", "residency priorities of the card memory the frame uses")
}

/// Objects given a priority, and calls that failed.
static SET: AtomicU64 = AtomicU64::new(0);
static FAILED: AtomicU64 = AtomicU64::new(0);

/// Gives `object` (a heap or a committed resource, just made for `pool`
/// at `place`) its pool's priority, if it has one (`LOW` applies to `Place::Pc`
/// staging/readback too per `larpcity#1450`).
pub(crate) fn set(object: &ID3D12Object, pool: Pool, place: Place) {
    let Some(priority) = of(pool) else { return };
    if place != Place::Card && priority != LOW {
        return;
    }
    apply_priority(object, pool.name(), priority);
}

/// Applies `priority` to a pageable `ID3D12Object` (heap or committed resource).
fn apply_priority(object: &ID3D12Object, label: &str, priority: D3D12_RESIDENCY_PRIORITY) {
    if !on() {
        return;
    }
    let Some(host) = crate::host::host() else { return };
    let (Ok(device), Ok(pageable)) = (host.device.cast::<ID3D12Device1>(), object.cast::<ID3D12Pageable>()) else {
        failed(label, "no ID3D12Device1 or not a pageable object");
        return;
    };
    // SAFETY: one live pageable object of this device and its priority.
    match unsafe { device.SetResidencyPriority(1, &Some(pageable), &priority) } {
        Ok(()) => {
            if SET.fetch_add(1, Relaxed) == 0 {
                tracing::info!(
                    "residency priority: tiered WDDM priorities active (HIGH: alias pool, textures, fed heap, \
                     binding, FG, sharpening; NORMAL: streamed, geometry, RT, copies; LOW: \
                     upload/readback/diagnostics; VICE8_RESIDENCY_PRIORITY=0 turns it off)"
                );
            }
        }
        Err(e) => failed(label, &e.to_string()),
    }
}

/// Sets `HIGH` priority on a committed texture/heap (RT, DSV, twin, card buffer heap).
pub(crate) fn set_high(object: &ID3D12Object) {
    apply_priority(object, "high", HIGH);
}

/// Sets `LOW` priority on a staging/upload/readback heap.
pub(crate) fn set_low(object: &ID3D12Object) {
    apply_priority(object, "low", LOW);
}

/// Counts a failure and says the first.
fn failed(label: &str, why: &str) {
    static SAID: AtomicBool = AtomicBool::new(false);
    FAILED.fetch_add(1, Relaxed);
    if !SAID.swap(true, Relaxed) {
        tracing::warn!(pool = label, why, "residency priority: not set (said once; counted)");
    }
}

/// Objects given a priority so far, and those whose call failed.
pub(crate) fn counts() -> (u64, u64) {
    (SET.load(Relaxed), FAILED.load(Relaxed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_frame_pools_are_high_and_the_rest_default() {
        for pool in crate::hostmem::POOLS {
            let want = match pool {
                Pool::AliasPool | Pool::Textures | Pool::FedHeap | Pool::Bind | Pool::FrameGen | Pool::Sharpen => {
                    Some(D3D12_RESIDENCY_PRIORITY_HIGH)
                }
                Pool::Upload | Pool::ReadBack | Pool::Diagnostics => Some(D3D12_RESIDENCY_PRIORITY_LOW),
                _ => None,
            };
            assert_eq!(of(pool), want, "{pool:?}");
        }
    }

    #[test]
    fn high_stays_below_maximum() {
        assert!((HIGH.0 as u32) < (D3D12_RESIDENCY_PRIORITY_MAXIMUM.0 as u32));
        assert!((LOW.0 as u32) < (D3D12_RESIDENCY_PRIORITY_NORMAL.0 as u32));
    }
}
