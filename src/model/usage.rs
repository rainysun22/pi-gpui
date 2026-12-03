//! Token usage and cost accounting for one assistant turn.

use super::*;

// ---------------------------------------------------------------- usage

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Usage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub total: u64,
    pub cost: f64,
}

impl Usage {
    pub fn from_value(v: &Value) -> Option<Self> {
        if !v.is_object() {
            return None;
        }
        let input = u(v, "input");
        let output = u(v, "output");
        if input == 0 && output == 0 && u(v, "totalTokens") == 0 {
            return None;
        }
        let total = {
            let t = u(v, "totalTokens");
            if t > 0 {
                t
            } else {
                input + output + u(v, "cacheRead") + u(v, "cacheWrite")
            }
        };
        let cost = v
            .get("cost")
            .map(|c| f(c, "total"))
            .unwrap_or_else(|| f(v, "cost"));
        Some(Self {
            input,
            output,
            cache_read: u(v, "cacheRead"),
            cache_write: u(v, "cacheWrite"),
            total,
            cost,
        })
    }

    pub fn summary(&self) -> String {
        let mut out = format!(
            "in {} · out {}",
            format_tokens(self.input),
            format_tokens(self.output)
        );
        if self.cache_read > 0 {
            out.push_str(&format!(" · cache {}", format_tokens(self.cache_read)));
        }
        if self.cost > 0.0 {
            out.push_str(&format!(" · {}", format_cost(self.cost)));
        }
        out
    }
}
