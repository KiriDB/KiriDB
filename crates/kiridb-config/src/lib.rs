mod net;
mod storage;
mod util;

pub use net::{NetConfig, TcpConfig, TlsConfig};
pub use storage::{
    AofConfig, Compression, EvictionConfig, EvictionPolicy, ExpirationConfig, FlatConfig,
    HnswConfig, MemoryConfig, PersistenceConfig, SnapshotConfig, StorageConfig, SyncPolicy,
    VectorAlgorithm, VectorConfig, VectorDtype, VectorMetric,
};

use serde::Deserialize;
use std::io;
use std::path::Path;

#[derive(Debug, Deserialize)]
pub struct Config {
    /// Networking configuration aspects of KiriDB.
    pub net: NetConfig,

    /// Controls the storage engine.
    pub storage: StorageConfig,
}

impl Config {
    /// Loads the configuration from the specified file path.
    pub fn load_configuration(path: &Path) -> Result<Self, io::Error> {
        if !path.exists() {
            return Err(io::ErrorKind::NotFound.into());
        }

        if !path.is_file() {
            return Err(io::ErrorKind::NotFound.into());
        }

        let contents = std::fs::read_to_string(path)?;

        let config: Self = kdl::de::from_str(&contents).map_err(|_| io::ErrorKind::InvalidData)?;
        let config = config.apply_env_vars();

        Ok(config)
    }

    /// Override file settings with valid KIRI_NET_* and KIRI_STORAGE_* values.
    fn apply_env_vars(mut self) -> Self {
        self.net = self.net.apply_env_vars();
        self.storage = self.storage.apply_env_vars();

        self
    }
}
