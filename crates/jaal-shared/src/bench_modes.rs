//! Benchmark configuration read from the environment. The Chromium browser
//! uses the sidebar scroll mode in `engine/scripts/bench.ts`.

use std::time::Duration;

pub const RUN_TIME: Duration = Duration::from_secs(5);
pub const SCROLL_PX_PER_FRAME: f32 = 40.;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct BenchConfig {
    /// `JAAL_BENCH_SCROLL=1`: scroll the sidebar rows for 5 s, then quit.
    pub scroll: bool,
}

impl BenchConfig {
    pub fn from_env() -> Self {
        Self::from_var(std::env::var("JAAL_BENCH_SCROLL").ok())
    }

    fn from_var(scroll: Option<String>) -> Self {
        Self {
            scroll: scroll.is_some_and(|v| v == "1"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrolling_is_on_only_when_set_to_1() {
        assert!(BenchConfig::from_var(Some("1".into())).scroll);
        assert!(!BenchConfig::from_var(Some("0".into())).scroll);
        assert!(!BenchConfig::from_var(None).scroll);
    }
}
