mod play;
mod recommend;

use crate::plugins::extractor::config::{self, PlatformConfig, ResourceType};

pub use recommend::recommend;

pub fn default_plugins() -> Vec<PlatformConfig> {
    config::load_default(ResourceType::Audio)
}
