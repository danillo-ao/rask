//! Adaptador do monitor de memória sobre o CDP do Hermes (SPEC-0006 seção 7).
use super::application::{HeapUsage, MemoryGateway};
use crate::contexts::session::public::CdpChannels;
use crate::shared_kernel::SessionId;
use async_trait::async_trait;
use serde_json::{Value, json};
use std::sync::Arc;

/// `Runtime.getHeapUsage` to [`HeapUsage`]; sizes may come as floats.
pub fn parse_heap_usage(r: &Value) -> Option<HeapUsage> {
    let bytes = |k: &str| r[k].as_f64().map(|f| f as i64);
    Some(HeapUsage { usage: bytes("usedSize")?, capacity: bytes("totalSize")? })
}

pub struct CdpMemoryGateway {
    channels: Arc<dyn CdpChannels>,
}

impl CdpMemoryGateway {
    pub fn new(channels: Arc<dyn CdpChannels>) -> Self {
        Self { channels }
    }
}

#[async_trait]
impl MemoryGateway for CdpMemoryGateway {
    async fn heap_usage(&self, id: &SessionId) -> Result<HeapUsage, String> {
        let r = self.channels.call(id, "Runtime.getHeapUsage", json!({})).await.map_err(|e| e.to_string())?;
        parse_heap_usage(&r).ok_or_else(|| "Resposta de memória inválida.".into())
    }

    async fn collect_garbage(&self, id: &SessionId) -> Result<(), String> {
        self.channels.call(id, "HeapProfiler.collectGarbage", json!({})).await.map(drop).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_0006_heap_usage_reads_used_and_total_size() {
        let h = parse_heap_usage(&json!({"usedSize": 1_048_576.0, "totalSize": 4_194_304})).unwrap();
        assert_eq!((h.usage, h.capacity), (1_048_576, 4_194_304));
        assert!(parse_heap_usage(&json!({"usedSize": 1})).is_none());
    }
}
