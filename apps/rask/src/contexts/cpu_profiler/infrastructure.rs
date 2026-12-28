//! Adaptador do CPU profiler sobre o domínio `Profiler` do CDP (SPEC-0005 seção 7).
use super::application::CpuGateway;
use super::domain::{CpuProfile, CpuSample, Micros, ProfileFunction, SamplingPeriod};
use crate::contexts::session::public::{CdpCallError, CdpChannels};
use crate::shared_kernel::{SessionId, SourceLocation, now_micros};
use async_trait::async_trait;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;

/// The engine's own root node: never a frame of a stack.
const ROOT: &str = "(root)";

/// Converts a CDP `Profile` (a node tree whose samples name leaf nodes) into the
/// domain profile: one function per distinct call frame, stacks top frame first.
/// The sample period is the mean of the time deltas, since the engine may not honour
/// the requested interval.
pub fn parse_profile(p: &Value, requested: Micros) -> CpuProfile {
    let nodes = p["nodes"].as_array().map_or(&[][..], Vec::as_slice);
    let mut functions: Vec<ProfileFunction> = vec![];
    let mut by_frame: HashMap<(String, String, i64, i64), usize> = HashMap::new();
    let mut function_of: HashMap<i64, Option<usize>> = HashMap::new();
    let mut parent: HashMap<i64, i64> = HashMap::new();
    for n in nodes {
        let Some(id) = n["id"].as_i64() else { continue };
        for c in n["children"].as_array().into_iter().flatten().filter_map(Value::as_i64) {
            parent.insert(c, id);
        }
        let f = &n["callFrame"];
        let name = f["functionName"].as_str().filter(|s| !s.is_empty()).unwrap_or("(anonymous)").to_string();
        if name == ROOT {
            function_of.insert(id, None);
            continue;
        }
        let url = f["url"].as_str().unwrap_or("").to_string();
        let (line, column) = (f["lineNumber"].as_i64().unwrap_or(-1), f["columnNumber"].as_i64().unwrap_or(-1));
        let index = *by_frame.entry((name.clone(), url.clone(), line, column)).or_insert_with(|| {
            functions.push(ProfileFunction {
                name,
                kind: String::new(),
                // CDP lines and columns start at 0.
                location: (!url.is_empty() && line >= 0).then(|| SourceLocation {
                    uri: url.clone(),
                    line: u32::try_from(line + 1).unwrap_or(u32::MAX),
                    column: u32::try_from(column + 1).ok().filter(|c| *c > 0),
                }),
                resolved_url: url,
            });
            functions.len() - 1
        });
        function_of.insert(id, Some(index));
    }
    let mut stacks: HashMap<i64, Vec<usize>> = HashMap::new();
    let mut stack_of = |leaf: i64| -> Vec<usize> {
        stacks
            .entry(leaf)
            .or_insert_with(|| {
                let mut stack = vec![];
                let mut at = Some(leaf);
                while let Some(id) = at.filter(|_| stack.len() <= nodes.len()) {
                    if let Some(Some(f)) = function_of.get(&id) {
                        stack.push(*f);
                    }
                    at = parent.get(&id).copied();
                }
                stack
            })
            .clone()
    };
    let start = p["startTime"].as_i64().unwrap_or(0);
    let deltas: Vec<i64> = p["timeDeltas"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
    let mut at = start;
    let samples: Vec<CpuSample> = p["samples"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, s)| {
            at += deltas.get(i).copied().unwrap_or(0);
            Some(CpuSample { timestamp: at, stack: stack_of(s.as_i64()?) })
        })
        .collect();
    let period = match deltas.iter().filter(|d| **d > 0).count() {
        0 => requested,
        n => deltas.iter().filter(|d| **d > 0).sum::<i64>() / i64::try_from(n).unwrap_or(1),
    };
    CpuProfile {
        functions,
        samples,
        sample_period: period.max(1),
        time_origin: start,
        time_extent: p["endTime"].as_i64().unwrap_or(start) - start,
    }
}

pub struct CdpCpuGateway {
    channels: Arc<dyn CdpChannels>,
}

impl CdpCpuGateway {
    pub fn new(channels: Arc<dyn CdpChannels>) -> Self {
        Self { channels }
    }
}

#[async_trait]
impl CpuGateway for CdpCpuGateway {
    async fn start(&self, id: &SessionId, period: SamplingPeriod) -> Result<Micros, String> {
        self.channels.call(id, "Profiler.enable", json!({})).await.map_err(|e| e.to_string())?;
        match self.channels.call(id, "Profiler.setSamplingInterval", json!({"interval": period.micros()})).await {
            Ok(_) | Err(CdpCallError::Protocol { .. }) => {} // an engine without it samples at its own rate
            Err(e) => return Err(e.to_string()),
        }
        self.channels.call(id, "Profiler.start", json!({})).await.map_err(|e| e.to_string())?;
        Ok(now_micros())
    }

    async fn stop(&self, id: &SessionId) -> Result<(Micros, CpuProfile), String> {
        let r = self.channels.call(id, "Profiler.stop", json!({})).await.map_err(|e| e.to_string())?;
        let stopped = now_micros();
        let requested = SamplingPeriod::default().micros();
        Ok((stopped, parse_profile(&r["profile"], requested)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_0005_profile_nodes_become_functions_and_top_first_stacks() {
        let p = parse_profile(
            &json!({
                "startTime": 1000, "endTime": 2000,
                "nodes": [
                    {"id": 1, "callFrame": {"functionName": "(root)", "url": "", "lineNumber": -1, "columnNumber": -1}, "children": [2, 4]},
                    {"id": 2, "callFrame": {"functionName": "render", "url": "http://localhost:8081/index.bundle", "lineNumber": 11, "columnNumber": 2}, "children": [3]},
                    {"id": 3, "callFrame": {"functionName": "", "url": "http://localhost:8081/index.bundle", "lineNumber": 40, "columnNumber": 0}},
                    {"id": 4, "callFrame": {"functionName": "(garbage collector)", "url": "", "lineNumber": -1, "columnNumber": -1}}
                ],
                "samples": [3, 2, 4, 99],
                "timeDeltas": [100, 300, 200, 200]
            }),
            250,
        );
        assert_eq!(
            p.functions.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
            ["render", "(anonymous)", "(garbage collector)"]
        );
        assert_eq!(
            p.functions[0].location,
            Some(SourceLocation { uri: "http://localhost:8081/index.bundle".into(), line: 12, column: Some(3) })
        );
        assert!(p.functions[2].location.is_none());
        assert_eq!(
            p.samples.iter().map(|s| s.stack.clone()).collect::<Vec<_>>(),
            [vec![1, 0], vec![0], vec![2], vec![]]
        );
        assert_eq!(p.samples.iter().map(|s| s.timestamp).collect::<Vec<_>>(), [1100, 1400, 1600, 1800]);
        assert_eq!((p.sample_period, p.time_origin, p.time_extent), (200, 1000, 1000));
    }

    #[test]
    fn empty_profile_keeps_the_requested_period() {
        let p = parse_profile(&json!({"nodes": [], "samples": [], "timeDeltas": []}), 250);
        assert_eq!((p.functions.len(), p.samples.len(), p.sample_period), (0, 0, 250));
    }
}
