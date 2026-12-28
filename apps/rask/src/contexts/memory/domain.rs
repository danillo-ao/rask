//! Domínio do monitor de memória (SPEC-0006). Rust puro: sem relógio, sem I/O.
use crate::shared_kernel::SessionId;
use std::collections::VecDeque;

/// Milliseconds since the Unix epoch.
pub type Millis = i64;

/// Samples and GC events older than this leave the timeline (SPEC-0006 section 5).
pub const RETENTION_MS: Millis = 10 * 60 * 1000;

/// One reading of the JS heap, in bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemorySample {
    pub timestamp: Millis,
    pub heap_usage: i64,
    pub heap_capacity: i64,
}

/// A garbage collection the user forced (glossary: GC forçado).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GcEvent {
    pub timestamp: Millis,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemoryEvent {
    MemorySampled { session_id: SessionId, sample: MemorySample },
    GcObserved { session_id: SessionId, gc: GcEvent },
}

/// Rolling window of samples and GC events of one session.
pub struct MemoryTimeline {
    session_id: SessionId,
    samples: VecDeque<MemorySample>,
    gcs: VecDeque<GcEvent>,
}

impl MemoryTimeline {
    pub fn new(session_id: SessionId) -> Self {
        Self { session_id, samples: VecDeque::new(), gcs: VecDeque::new() }
    }

    /// Drops a sample that is not newer than the last one (SPEC-0006 CA-02).
    pub fn add_sample(&mut self, sample: MemorySample) -> Option<MemoryEvent> {
        if self.samples.back().is_some_and(|l| sample.timestamp <= l.timestamp) {
            return None;
        }
        self.evict(sample.timestamp);
        self.samples.push_back(sample.clone());
        Some(MemoryEvent::MemorySampled { session_id: self.session_id.clone(), sample })
    }

    pub fn add_gc(&mut self, gc: GcEvent) -> MemoryEvent {
        self.evict(gc.timestamp);
        self.gcs.push_back(gc.clone());
        MemoryEvent::GcObserved { session_id: self.session_id.clone(), gc }
    }

    fn evict(&mut self, now: Millis) {
        let limit = now - RETENTION_MS;
        while self.samples.front().is_some_and(|s| s.timestamp < limit) {
            self.samples.pop_front();
        }
        while self.gcs.front().is_some_and(|g| g.timestamp < limit) {
            self.gcs.pop_front();
        }
    }

    pub fn samples(&self) -> Vec<MemorySample> {
        self.samples.iter().cloned().collect()
    }

    pub fn gcs(&self) -> Vec<GcEvent> {
        self.gcs.iter().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(t: Millis) -> MemorySample {
        MemorySample { timestamp: t, heap_usage: 1, heap_capacity: 2 }
    }

    #[test]
    fn spec_0006_ca_02_sample_not_newer_than_the_last_is_dropped() {
        let mut t = MemoryTimeline::new(SessionId("a".into()));
        assert!(t.add_sample(sample(1000)).is_some());
        assert!(t.add_sample(sample(1000)).is_none());
        assert!(t.add_sample(sample(900)).is_none());
        assert_eq!(t.samples().len(), 1);
    }

    #[test]
    fn spec_0006_ca_03_only_the_last_ten_minutes_remain() {
        let mut t = MemoryTimeline::new(SessionId("a".into()));
        for s in 0..=660 {
            t.add_sample(sample(s * 1000));
        }
        t.add_gc(GcEvent { timestamp: 0, reason: None });
        t.add_gc(GcEvent { timestamp: 660_000, reason: None });
        let s = t.samples();
        assert_eq!((s.first().unwrap().timestamp, s.last().unwrap().timestamp), (60_000, 660_000));
        assert_eq!(t.gcs().len(), 1);
    }
}
