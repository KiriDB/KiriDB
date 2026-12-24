use serde::{Deserialize, Deserializer};
use std::str::FromStr;
use std::time::Duration;

pub(super) fn env_value<T: FromStr>(name: &str) -> Option<T> {
    std::env::var(name).ok()?.parse().ok()
}

pub(super) fn env_duration(name: &str) -> Option<Duration> {
    env_value::<humantime::Duration>(name).map(Duration::from)
}

/// KDL presents omitted child nodes as None when deserializing an Option.
pub(super) fn deserialize_section<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}
