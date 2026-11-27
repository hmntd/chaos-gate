use std::cmp::Ordering;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering as AtomicOrdering};
use std::time::{Duration, Instant};

use crate::slo::types::RequestOutcome;

/// Packed 64-bit layout per ring-buffer slot (zero heap allocations, tear-free atomic reads):
/// - bits  0..10 (10 bits): HTTP status code (`0` = empty slot, `1..=1023` = recorded status)
/// - bit  10     ( 1 bit ): `fault_injected` flag
/// - bits 11..31 (20 bits): duration in tenths of a millisecond (`0.1ms` precision up to ~104.8s)
/// - bits 31..64 (33 bits): milliseconds since `epoch` (up to ~99.4 days)
const STATUS_MASK: u64 = 0x3FF;
const FAULT_BIT: u64 = 1 << 10;
const DURATION_SHIFT: u32 = 11;
const DURATION_MASK: u64 = 0xF_FFFF;
const OFFSET_SHIFT: u32 = 31;
const OFFSET_MASK: u64 = (1u64 << 33) - 1;

#[derive(Debug, Clone, Copy)]
pub struct SampledOutcome {
    pub status: u16,
    pub duration_ms: f64,
    pub fault_injected: bool,
}

/// Lock-free, zero-allocation ring buffer for recording per-route request outcomes.
pub struct RouteRingBuffer {
    epoch: Instant,
    head: AtomicUsize,
    slots: Box<[AtomicU64]>,
}

impl RouteRingBuffer {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        let slots = (0..cap)
            .map(|_| AtomicU64::new(0))
            .collect::<Vec<_>>()
            .into_boxed_slice();
        Self {
            epoch: Instant::now(),
            head: AtomicUsize::new(0),
            slots,
        }
    }

    #[inline]
    pub fn record(&self, outcome: RequestOutcome) {
        let status = (outcome.status.clamp(1, 1023)) as u64;
        let fault = if outcome.fault_injected { FAULT_BIT } else { 0 };
        let duration_tenths = (outcome.duration_ms * 10.0)
            .round()
            .clamp(0.0, DURATION_MASK as f64) as u64;
        let offset_ms = (outcome
            .timestamp
            .saturating_duration_since(self.epoch)
            .as_millis() as u64)
            & OFFSET_MASK;

        let packed =
            status | fault | (duration_tenths << DURATION_SHIFT) | (offset_ms << OFFSET_SHIFT);

        let idx = self.head.fetch_add(1, AtomicOrdering::Relaxed) % self.slots.len();
        self.slots[idx].store(packed, AtomicOrdering::Release);
    }

    pub fn snapshot(&self, window: Duration) -> Vec<SampledOutcome> {
        let now_offset_ms = (Instant::now()
            .saturating_duration_since(self.epoch)
            .as_millis() as u64)
            & OFFSET_MASK;
        let window_ms = window.as_millis() as u64;

        let mut out = Vec::new();
        for slot in &self.slots {
            let packed = slot.load(AtomicOrdering::Acquire);
            let status = (packed & STATUS_MASK) as u16;
            if status == 0 {
                continue;
            }

            let offset_ms = (packed >> OFFSET_SHIFT) & OFFSET_MASK;
            let age_ms = now_offset_ms.wrapping_sub(offset_ms) & OFFSET_MASK;
            if age_ms <= window_ms {
                let fault_injected = (packed & FAULT_BIT) != 0;
                let duration_tenths = (packed >> DURATION_SHIFT) & DURATION_MASK;
                out.push(SampledOutcome {
                    status,
                    duration_ms: duration_tenths as f64 / 10.0,
                    fault_injected,
                });
            }
        }
        out
    }
}

/// Computes the 95th percentile in $O(n)$ average time using quickselect (`select_nth_unstable_by`).
pub fn compute_p95(durations: &mut [f64]) -> f64 {
    if durations.is_empty() {
        return 0.0;
    }
    let p95_idx = ((durations.len() as f64 * 0.95).ceil() as usize)
        .saturating_sub(1)
        .min(durations.len() - 1);
    let (_, nth, _) = durations
        .select_nth_unstable_by(p95_idx, |a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    *nth
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_buffer_packs_and_filters_by_window() {
        let buf = RouteRingBuffer::new(4);
        let now = Instant::now();
        buf.record(RequestOutcome {
            timestamp: now,
            status: 503,
            duration_ms: 123.4,
            fault_injected: true,
        });
        buf.record(RequestOutcome {
            timestamp: now,
            status: 200,
            duration_ms: 12.5,
            fault_injected: false,
        });

        let snap = buf.snapshot(Duration::from_secs(10));
        assert_eq!(snap.len(), 2);
        assert!(
            snap.iter().any(|s| s.status == 503
                && s.fault_injected
                && (s.duration_ms - 123.4).abs() < 0.11)
        );
        assert!(
            snap.iter().any(|s| s.status == 200
                && !s.fault_injected
                && (s.duration_ms - 12.5).abs() < 0.11)
        );
    }

    #[test]
    fn compute_p95_uses_quickselect_accurately() {
        let mut samples: Vec<f64> = (1..=100).map(|n| n as f64).collect();
        assert_eq!(compute_p95(&mut samples), 95.0);
        assert_eq!(compute_p95(&mut []), 0.0);
    }
}
