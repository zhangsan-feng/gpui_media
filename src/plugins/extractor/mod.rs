// Recommendation extraction currently has integration-test consumers only.
#[cfg(test)]
pub mod audio;
mod config;
mod template;
#[cfg(test)]
mod test;
pub mod video;
