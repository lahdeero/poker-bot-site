//! Optional preflop CFR+ blueprint artifact loaded from JSON (embedded by
//! default). Nodes are keyed by name with a fixed action order; missing or
//! malformed artifacts fall back to the built-in mixed chart in `preflop`.

use serde_json::Value;
use std::collections::HashMap;

pub const ARTIFACT_JSON: &str = include_str!("../assets/preflop_blueprint.json");

#[derive(Clone, Debug)]
pub struct PreflopBlueprint {
    pub version: u64,
    pub iterations: u64,
    pub nodes: HashMap<String, Vec<Vec<f64>>>,
}

pub const NODE_SB_OPEN: &str = "sb_open";
pub const NODE_BB_VS_LIMP: &str = "bb_vs_limp";
pub const NODE_SB_VS_LIMP_RAISE: &str = "sb_vs_limp_raise";
pub const NODE_BB_VS_RAISE: &str = "bb_vs_raise";
pub const NODE_SB_VS_3BET: &str = "sb_vs_3bet";
pub const NODE_BB_VS_4BET: &str = "bb_vs_4bet";
pub const NODE_BB_VS_LIMP_3BET: &str = "bb_vs_limp_3bet";

impl PreflopBlueprint {
    pub fn load(path: Option<&str>) -> Option<Self> {
        let raw_owned;
        let raw = if let Some(path) = path {
            raw_owned = std::fs::read_to_string(path).ok()?;
            raw_owned.as_str()
        } else {
            ARTIFACT_JSON
        };
        Self::parse(raw)
    }

    pub fn parse(raw: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(raw).ok()?;
        let version = value.get("version")?.as_u64()?;
        if version != 1 {
            return None;
        }
        let iterations = value.get("iterations").and_then(Value::as_u64).unwrap_or(0);
        let mut nodes = HashMap::new();
        let object = value.get("nodes")?.as_object()?;
        for (name, rows) in object {
            let rows = rows.as_array()?;
            if rows.len() != 169 {
                return None;
            }
            let mut parsed_rows = Vec::with_capacity(169);
            for row in rows {
                let row = row.as_array()?;
                if row.is_empty() || row.len() > 4 {
                    return None;
                }
                let mut probabilities = Vec::with_capacity(row.len());
                let mut sum = 0.0;
                for item in row {
                    let probability = item.as_f64()?;
                    if !probability.is_finite() || probability < 0.0 {
                        return None;
                    }
                    sum += probability;
                    probabilities.push(probability);
                }
                if sum <= 0.0 {
                    return None;
                }
                for probability in &mut probabilities {
                    *probability /= sum;
                }
                parsed_rows.push(probabilities);
            }
            nodes.insert(name.clone(), parsed_rows);
        }
        if nodes.is_empty() {
            return None;
        }
        Some(Self {
            version,
            iterations,
            nodes,
        })
    }

    pub fn probabilities(&self, node: &str, class_index: usize) -> Option<&[f64]> {
        self.nodes
            .get(node)
            .and_then(|rows| rows.get(class_index))
            .map(Vec::as_slice)
    }
}
