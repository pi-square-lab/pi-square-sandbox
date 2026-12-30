use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct StatsigMetricsSettings {
    pub environment: String,
    #[serde(default)]
    pub sdk_key: Option<String>,
    #[serde(default)]
    pub api_url: Option<String>,
}

#[derive(Clone, Copy, Debug)]
pub enum BlockingMetricsDestination {
    Statsig,
}

#[derive(Clone, Debug)]
pub struct BlockingHttpService<'a> {
    pub environment: &'a str,
    pub name: &'a str,
    pub version: &'a str,
}

impl<'a> BlockingHttpService<'a> {
    pub fn metrics(&self, _destination: BlockingMetricsDestination) -> Result<Option<OtelProvider>, String> {
        Ok(None)
    }
}

#[derive(Clone, Debug, Default)]
pub struct MetricsClient;

impl MetricsClient {
    pub fn counter(&self, _name: &str, _inc: i64, _tags: &[(&str, &str)]) -> Result<(), std::io::Error> {
        Ok(())
    }
}

#[derive(Clone, Debug, Default)]
pub struct OtelProvider;

impl OtelProvider {
    pub fn metrics(&self) -> Option<&MetricsClient> {
        None
    }
    pub fn shutdown(self) {}
}

pub fn global() -> Option<&'static MetricsClient> {
    None
}

pub fn global_statsig_metrics_settings() -> Option<StatsigMetricsSettings> {
    None
}
