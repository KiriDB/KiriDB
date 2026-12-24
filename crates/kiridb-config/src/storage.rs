use crate::util::{deserialize_section, env_duration, env_value};
use bytesize::ByteSize;
use serde::{Deserialize, Deserializer};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;

fn deserialize_shards<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u32>, D::Error> {
    let Some(shards) = Option::<u32>::deserialize(deserializer)? else {
        return Ok(None);
    };

    if !shards.is_power_of_two() {
        return Err(serde::de::Error::custom("shards must be a power of two"));
    }

    Ok(Some(shards))
}

fn deserialize_target_memory_ratio<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<u8>, D::Error> {
    let Some(ratio) = Option::<u8>::deserialize(deserializer)? else {
        return Ok(None);
    };

    if !(1..=100).contains(&ratio) {
        return Err(serde::de::Error::custom(
            "target_memory_ratio must be between 1 and 100",
        ));
    }

    Ok(Some(ratio))
}

/// How a shard handles writes when it reaches its memory limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EvictionPolicy {
    /// Reject writes that require additional memory.
    None,

    /// Evict the least recently used entries.
    Lru,

    /// Evict the least frequently used entries.
    Lfu,

    /// Evict randomly selected entries.
    Random,

    /// Evict entries closest to expiration.
    Ttl,

    /// Evict entries in insertion order, oldest first.
    Fifo,

    /// Approximate least recently used eviction with less bookkeeping.
    Clock,
}

impl FromStr for EvictionPolicy {
    type Err = serde::de::value::Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::deserialize(serde::de::value::StrDeserializer::new(value))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Compression {
    None,
    Lz4,
    Zstd,
}

impl FromStr for Compression {
    type Err = serde::de::value::Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::deserialize(serde::de::value::StrDeserializer::new(value))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncPolicy {
    Always,
    Periodic,
}

impl FromStr for SyncPolicy {
    type Err = serde::de::value::Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::deserialize(serde::de::value::StrDeserializer::new(value))
    }
}

/// Algorithm used to find nearest neighbors in a vector index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VectorAlgorithm {
    /// Scan all vectors to find the exact nearest neighbors.
    Flat,

    /// Search a hierarchical navigable small world graph for approximate nearest neighbors.
    Hnsw,
}

impl FromStr for VectorAlgorithm {
    type Err = serde::de::value::Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::deserialize(serde::de::value::StrDeserializer::new(value))
    }
}

/// Metric used to rank vectors against a query vector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VectorMetric {
    /// Rank higher cosine similarity first, comparing vector direction.
    Cosine,
    
    /// Rank shorter Euclidean distances first.
    Euclidean,
    
    /// Rank larger dot products first, taking both direction and magnitude into account.
    Dot,
}

impl FromStr for VectorMetric {
    type Err = serde::de::value::Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::deserialize(serde::de::value::StrDeserializer::new(value))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VectorDtype {
    F16,
    F32,
    F64,
}

impl FromStr for VectorDtype {
    type Err = serde::de::value::Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::deserialize(serde::de::value::StrDeserializer::new(value))
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct StorageConfig {
    /// Number of independent shards, must be a power of two.
    #[serde(deserialize_with = "deserialize_shards")]
    shards: Option<u32>,

    /// Maximum amount of memory available per independent shard.
    ///
    /// Total storage budget = shards * memory_per_shard.
    memory_per_shard: Option<ByteSize>,

    /// Maximum size of a single key.
    max_key_size: Option<ByteSize>,

    /// Maximum size of a single value.
    max_value_size: Option<ByteSize>,

    /// Expected number of entries for preallocation across all shards.
    initial_capacity: Option<u64>,

    /// Policy and limits for reclaiming memory when a shard is full.
    #[serde(deserialize_with = "deserialize_section")]
    eviction: EvictionConfig,

    /// Entry lifetimes and background cleanup of expired entries.
    #[serde(deserialize_with = "deserialize_section")]
    expiration: ExpirationConfig,

    /// Background deallocation and hash table shrinking.
    #[serde(deserialize_with = "deserialize_section")]
    memory: MemoryConfig,

    /// Disk storage, startup recovery, and handling of persistence errors.
    #[serde(deserialize_with = "deserialize_section")]
    persistence: PersistenceConfig,

    /// Vector search limits, defaults, and index settings.
    #[serde(deserialize_with = "deserialize_section")]
    vector: VectorConfig,
}

impl StorageConfig {
    const DEFAULT_SHARDS: u32 = 8;
    const DEFAULT_MEMORY_PER_SHARD: ByteSize = ByteSize::mib(128);
    const DEFAULT_MAX_KEY_SIZE: ByteSize = ByteSize::kib(64);
    const DEFAULT_MAX_VALUE_SIZE: ByteSize = ByteSize::mib(16);
    const DEFAULT_INITIAL_CAPACITY: u64 = 65536;

    pub(super) fn apply_env_vars(mut self) -> Self {
        if let Some(shards) =
            env_value::<u32>("KIRI_STORAGE_SHARDS").filter(|v| v.is_power_of_two())
        {
            self.shards = Some(shards);
        }

        if let Some(memory_per_shard) = env_value("KIRI_STORAGE_MEMORY_PER_SHARD") {
            self.memory_per_shard = Some(memory_per_shard);
        }

        if let Some(max_key_size) = env_value("KIRI_STORAGE_MAX_KEY_SIZE") {
            self.max_key_size = Some(max_key_size);
        }

        if let Some(max_value_size) = env_value("KIRI_STORAGE_MAX_VALUE_SIZE") {
            self.max_value_size = Some(max_value_size);
        }

        if let Some(initial_capacity) = env_value("KIRI_STORAGE_INITIAL_CAPACITY") {
            self.initial_capacity = Some(initial_capacity);
        }

        self.eviction = self.eviction.apply_env_vars();
        self.expiration = self.expiration.apply_env_vars();
        self.memory = self.memory.apply_env_vars();
        self.persistence = self.persistence.apply_env_vars();
        self.vector = self.vector.apply_env_vars();

        self
    }

    pub fn shards(&self) -> u32 {
        self.shards.unwrap_or(Self::DEFAULT_SHARDS)
    }

    pub fn memory_per_shard(&self) -> ByteSize {
        self.memory_per_shard
            .unwrap_or(Self::DEFAULT_MEMORY_PER_SHARD)
    }

    pub fn max_key_size(&self) -> ByteSize {
        self.max_key_size.unwrap_or(Self::DEFAULT_MAX_KEY_SIZE)
    }

    pub fn max_value_size(&self) -> ByteSize {
        self.max_value_size.unwrap_or(Self::DEFAULT_MAX_VALUE_SIZE)
    }

    pub fn initial_capacity(&self) -> u64 {
        self.initial_capacity
            .unwrap_or(Self::DEFAULT_INITIAL_CAPACITY)
    }

    pub fn eviction(&self) -> &EvictionConfig {
        &self.eviction
    }

    pub fn expiration(&self) -> &ExpirationConfig {
        &self.expiration
    }

    pub fn memory(&self) -> &MemoryConfig {
        &self.memory
    }

    pub fn persistence(&self) -> &PersistenceConfig {
        &self.persistence
    }

    pub fn vector(&self) -> &VectorConfig {
        &self.vector
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct EvictionConfig {
    /// Eviction policy to use when a shard reaches its memory limit.
    policy: Option<EvictionPolicy>,

    /// Whether entries without expiration are eligible for eviction.
    ///
    /// Ignored when policy=ttl.
    include_persistent: Option<bool>,

    /// Number of candidates sampled during approximate eviction.
    ///
    /// Higher values improve accuracy at the cost of CPU time.
    sample_size: Option<u32>,

    /// Target shard memory usage after eviction, from 1 to 100 percent.
    #[serde(deserialize_with = "deserialize_target_memory_ratio")]
    target_memory_ratio: Option<u8>,

    /// How frequently LFU frequency counters decay.
    ///
    /// Only applicable when policy=lfu.
    #[serde(default, with = "humantime_serde")]
    lfu_decay_interval: Option<Duration>,

    /// Maximum amount of time spent evicting entries per attempt.
    ///
    /// Writes are rejected if insufficient memory is reclaimed.
    #[serde(default, with = "humantime_serde")]
    time_budget: Option<Duration>,
}

impl EvictionConfig {
    const DEFAULT_POLICY: EvictionPolicy = EvictionPolicy::None;
    const DEFAULT_INCLUDE_PERSISTENT: bool = true;
    const DEFAULT_SAMPLE_SIZE: u32 = 8;
    const DEFAULT_TARGET_MEMORY_RATIO: u8 = 95;
    const DEFAULT_LFU_DECAY_INTERVAL: Duration = Duration::from_mins(1);
    const DEFAULT_TIME_BUDGET: Duration = Duration::from_millis(5);

    fn apply_env_vars(mut self) -> Self {
        if let Some(policy) = env_value("KIRI_STORAGE_EVICTION_POLICY") {
            self.policy = Some(policy);
        }

        if let Some(include_persistent) = env_value("KIRI_STORAGE_EVICTION_INCLUDE_PERSISTENT") {
            self.include_persistent = Some(include_persistent);
        }

        if let Some(sample_size) = env_value("KIRI_STORAGE_EVICTION_SAMPLE_SIZE") {
            self.sample_size = Some(sample_size);
        }

        if let Some(target_memory_ratio) =
            env_value("KIRI_STORAGE_EVICTION_TARGET_MEMORY_RATIO").filter(|v| (1..=100).contains(v))
        {
            self.target_memory_ratio = Some(target_memory_ratio);
        }

        if let Some(lfu_decay_interval) = env_duration("KIRI_STORAGE_EVICTION_LFU_DECAY_INTERVAL") {
            self.lfu_decay_interval = Some(lfu_decay_interval);
        }

        if let Some(time_budget) = env_duration("KIRI_STORAGE_EVICTION_TIME_BUDGET") {
            self.time_budget = Some(time_budget);
        }

        self
    }

    pub fn policy(&self) -> EvictionPolicy {
        self.policy.unwrap_or(Self::DEFAULT_POLICY)
    }

    pub fn include_persistent(&self) -> bool {
        self.include_persistent
            .unwrap_or(Self::DEFAULT_INCLUDE_PERSISTENT)
    }

    pub fn sample_size(&self) -> u32 {
        self.sample_size.unwrap_or(Self::DEFAULT_SAMPLE_SIZE)
    }

    pub fn target_memory_ratio(&self) -> u8 {
        self.target_memory_ratio
            .unwrap_or(Self::DEFAULT_TARGET_MEMORY_RATIO)
    }

    pub fn lfu_decay_interval(&self) -> Duration {
        self.lfu_decay_interval
            .unwrap_or(Self::DEFAULT_LFU_DECAY_INTERVAL)
    }

    pub fn time_budget(&self) -> Duration {
        self.time_budget.unwrap_or(Self::DEFAULT_TIME_BUDGET)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ExpirationConfig {
    /// Default lifetime of newly inserted entries, 0 for no expiration.
    #[serde(default, with = "humantime_serde")]
    default_ttl: Option<Duration>,

    /// Maximum lifetime allowed for an entry, 0 for unlimited.
    #[serde(default, with = "humantime_serde")]
    max_ttl: Option<Duration>,

    /// Whether expired entries are actively collected in the background.
    ///
    /// Expired entries are always checked when accessed.
    active: Option<bool>,

    /// How frequently expired entries are actively collected.
    #[serde(default, with = "humantime_serde")]
    sweep_interval: Option<Duration>,

    /// Maximum number of entries inspected per shard per sweep.
    sweep_size: Option<u32>,

    /// Maximum amount of time spent collecting expired entries per shard.
    #[serde(default, with = "humantime_serde")]
    time_budget: Option<Duration>,
}

impl ExpirationConfig {
    const DEFAULT_DEFAULT_TTL: Duration = Duration::from_secs(0);
    const DEFAULT_MAX_TTL: Duration = Duration::from_secs(0);
    const DEFAULT_ACTIVE: bool = true;
    const DEFAULT_SWEEP_INTERVAL: Duration = Duration::from_secs(1);
    const DEFAULT_SWEEP_SIZE: u32 = 1024;
    const DEFAULT_TIME_BUDGET: Duration = Duration::from_millis(5);

    fn apply_env_vars(mut self) -> Self {
        if let Some(default_ttl) = env_duration("KIRI_STORAGE_EXPIRATION_DEFAULT_TTL") {
            self.default_ttl = Some(default_ttl);
        }

        if let Some(max_ttl) = env_duration("KIRI_STORAGE_EXPIRATION_MAX_TTL") {
            self.max_ttl = Some(max_ttl);
        }

        if let Some(active) = env_value("KIRI_STORAGE_EXPIRATION_ACTIVE") {
            self.active = Some(active);
        }

        if let Some(sweep_interval) = env_duration("KIRI_STORAGE_EXPIRATION_SWEEP_INTERVAL") {
            self.sweep_interval = Some(sweep_interval);
        }

        if let Some(sweep_size) = env_value("KIRI_STORAGE_EXPIRATION_SWEEP_SIZE") {
            self.sweep_size = Some(sweep_size);
        }

        if let Some(time_budget) = env_duration("KIRI_STORAGE_EXPIRATION_TIME_BUDGET") {
            self.time_budget = Some(time_budget);
        }

        self
    }

    pub fn default_ttl(&self) -> Duration {
        self.default_ttl.unwrap_or(Self::DEFAULT_DEFAULT_TTL)
    }

    pub fn max_ttl(&self) -> Duration {
        self.max_ttl.unwrap_or(Self::DEFAULT_MAX_TTL)
    }

    pub fn active(&self) -> bool {
        self.active.unwrap_or(Self::DEFAULT_ACTIVE)
    }

    pub fn sweep_interval(&self) -> Duration {
        self.sweep_interval.unwrap_or(Self::DEFAULT_SWEEP_INTERVAL)
    }

    pub fn sweep_size(&self) -> u32 {
        self.sweep_size.unwrap_or(Self::DEFAULT_SWEEP_SIZE)
    }

    pub fn time_budget(&self) -> Duration {
        self.time_budget.unwrap_or(Self::DEFAULT_TIME_BUDGET)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct MemoryConfig {
    /// Whether large entries are deallocated in the background.
    lazy_free: Option<bool>,

    /// Minimum size of an entry eligible for background deallocation.
    lazy_free_threshold: Option<ByteSize>,

    /// Maximum amount of memory awaiting background deallocation.
    ///
    /// Additional entries are deallocated synchronously.
    max_pending_free: Option<ByteSize>,

    /// Whether to reclaim unused hash table capacity in the background.
    auto_shrink: Option<bool>,

    /// How frequently unused capacity is evaluated for reclamation.
    #[serde(default, with = "humantime_serde")]
    shrink_interval: Option<Duration>,

    /// Percentage of occupied capacity below which shrinking is attempted.
    shrink_threshold: Option<u8>,
}

impl MemoryConfig {
    const DEFAULT_LAZY_FREE: bool = true;
    const DEFAULT_LAZY_FREE_THRESHOLD: ByteSize = ByteSize::kib(64);
    const DEFAULT_MAX_PENDING_FREE: ByteSize = ByteSize::mib(64);
    const DEFAULT_AUTO_SHRINK: bool = true;
    const DEFAULT_SHRINK_INTERVAL: Duration = Duration::from_mins(5);
    const DEFAULT_SHRINK_THRESHOLD: u8 = 25;

    fn apply_env_vars(mut self) -> Self {
        if let Some(lazy_free) = env_value("KIRI_STORAGE_MEMORY_LAZY_FREE") {
            self.lazy_free = Some(lazy_free);
        }

        if let Some(lazy_free_threshold) = env_value("KIRI_STORAGE_MEMORY_LAZY_FREE_THRESHOLD") {
            self.lazy_free_threshold = Some(lazy_free_threshold);
        }

        if let Some(max_pending_free) = env_value("KIRI_STORAGE_MEMORY_MAX_PENDING_FREE") {
            self.max_pending_free = Some(max_pending_free);
        }

        if let Some(auto_shrink) = env_value("KIRI_STORAGE_MEMORY_AUTO_SHRINK") {
            self.auto_shrink = Some(auto_shrink);
        }

        if let Some(shrink_interval) = env_duration("KIRI_STORAGE_MEMORY_SHRINK_INTERVAL") {
            self.shrink_interval = Some(shrink_interval);
        }

        if let Some(shrink_threshold) = env_value("KIRI_STORAGE_MEMORY_SHRINK_THRESHOLD") {
            self.shrink_threshold = Some(shrink_threshold);
        }

        self
    }

    pub fn lazy_free(&self) -> bool {
        self.lazy_free.unwrap_or(Self::DEFAULT_LAZY_FREE)
    }

    pub fn lazy_free_threshold(&self) -> ByteSize {
        self.lazy_free_threshold
            .unwrap_or(Self::DEFAULT_LAZY_FREE_THRESHOLD)
    }

    pub fn max_pending_free(&self) -> ByteSize {
        self.max_pending_free
            .unwrap_or(Self::DEFAULT_MAX_PENDING_FREE)
    }

    pub fn auto_shrink(&self) -> bool {
        self.auto_shrink.unwrap_or(Self::DEFAULT_AUTO_SHRINK)
    }

    pub fn shrink_interval(&self) -> Duration {
        self.shrink_interval
            .unwrap_or(Self::DEFAULT_SHRINK_INTERVAL)
    }

    pub fn shrink_threshold(&self) -> u8 {
        self.shrink_threshold
            .unwrap_or(Self::DEFAULT_SHRINK_THRESHOLD)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct PersistenceConfig {
    /// Whether to enable disk persistence.
    enabled: Option<bool>,

    /// Default path for database files.
    path: Option<PathBuf>,

    /// Minimum amount of free disk space required for persistence.
    min_free_space: Option<ByteSize>,

    /// Whether to reject new writes when persistence fails.
    stop_writes_on_error: Option<bool>,

    /// Whether to restore persisted data during startup.
    load_on_startup: Option<bool>,

    /// Snapshot creation, retention, compression, and verification.
    #[serde(deserialize_with = "deserialize_section")]
    snapshot: SnapshotConfig,

    /// Buffering, synchronization, and rewriting of the append-only file.
    #[serde(deserialize_with = "deserialize_section")]
    aof: AofConfig,
}

impl PersistenceConfig {
    const DEFAULT_ENABLED: bool = false;
    const DEFAULT_MIN_FREE_SPACE: ByteSize = ByteSize::gib(1);
    const DEFAULT_STOP_WRITES_ON_ERROR: bool = true;
    const DEFAULT_LOAD_ON_STARTUP: bool = true;

    fn apply_env_vars(mut self) -> Self {
        if let Some(enabled) = env_value("KIRI_STORAGE_PERSISTENCE_ENABLED") {
            self.enabled = Some(enabled);
        }

        if let Some(path) = env_value("KIRI_STORAGE_PERSISTENCE_PATH") {
            self.path = Some(path);
        }

        if let Some(min_free_space) = env_value("KIRI_STORAGE_PERSISTENCE_MIN_FREE_SPACE") {
            self.min_free_space = Some(min_free_space);
        }

        if let Some(stop_writes_on_error) =
            env_value("KIRI_STORAGE_PERSISTENCE_STOP_WRITES_ON_ERROR")
        {
            self.stop_writes_on_error = Some(stop_writes_on_error);
        }

        if let Some(load_on_startup) = env_value("KIRI_STORAGE_PERSISTENCE_LOAD_ON_STARTUP") {
            self.load_on_startup = Some(load_on_startup);
        }

        self.snapshot = self.snapshot.apply_env_vars();
        self.aof = self.aof.apply_env_vars();

        self
    }

    pub fn enabled(&self) -> bool {
        self.enabled.unwrap_or(Self::DEFAULT_ENABLED)
    }

    pub fn path(&self) -> &Path {
        self.path.as_deref().unwrap_or_else(|| Path::new("data/db"))
    }

    pub fn min_free_space(&self) -> ByteSize {
        self.min_free_space.unwrap_or(Self::DEFAULT_MIN_FREE_SPACE)
    }

    pub fn stop_writes_on_error(&self) -> bool {
        self.stop_writes_on_error
            .unwrap_or(Self::DEFAULT_STOP_WRITES_ON_ERROR)
    }

    pub fn load_on_startup(&self) -> bool {
        self.load_on_startup
            .unwrap_or(Self::DEFAULT_LOAD_ON_STARTUP)
    }

    pub fn snapshot(&self) -> &SnapshotConfig {
        &self.snapshot
    }

    pub fn aof(&self) -> &AofConfig {
        &self.aof
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct SnapshotConfig {
    /// Whether to enable periodic snapshots.
    enabled: Option<bool>,

    /// How frequently a snapshot is attempted.
    #[serde(default, with = "humantime_serde")]
    interval: Option<Duration>,

    /// Minimum number of changes required to create a snapshot.
    min_changes: Option<u64>,

    /// Whether to create a final snapshot during graceful shutdown.
    on_shutdown: Option<bool>,

    /// Maximum number of previous snapshots to retain.
    ///
    /// 0 retains only the latest successful snapshot.
    retention: Option<u32>,

    /// Compression algorithm used for snapshot files.
    compression: Option<Compression>,

    /// Compression level used when compression=zstd.
    compression_level: Option<u8>,

    /// Whether to verify snapshot checksums during restoration.
    verify_checksum: Option<bool>,
}

impl SnapshotConfig {
    const DEFAULT_ENABLED: bool = true;
    const DEFAULT_INTERVAL: Duration = Duration::from_mins(15);
    const DEFAULT_MIN_CHANGES: u64 = 1000;
    const DEFAULT_ON_SHUTDOWN: bool = true;
    const DEFAULT_RETENTION: u32 = 2;
    const DEFAULT_COMPRESSION: Compression = Compression::Lz4;
    const DEFAULT_COMPRESSION_LEVEL: u8 = 3;
    const DEFAULT_VERIFY_CHECKSUM: bool = true;

    fn apply_env_vars(mut self) -> Self {
        if let Some(enabled) = env_value("KIRI_STORAGE_PERSISTENCE_SNAPSHOT_ENABLED") {
            self.enabled = Some(enabled);
        }

        if let Some(interval) = env_duration("KIRI_STORAGE_PERSISTENCE_SNAPSHOT_INTERVAL") {
            self.interval = Some(interval);
        }

        if let Some(min_changes) = env_value("KIRI_STORAGE_PERSISTENCE_SNAPSHOT_MIN_CHANGES") {
            self.min_changes = Some(min_changes);
        }

        if let Some(on_shutdown) = env_value("KIRI_STORAGE_PERSISTENCE_SNAPSHOT_ON_SHUTDOWN") {
            self.on_shutdown = Some(on_shutdown);
        }

        if let Some(retention) = env_value("KIRI_STORAGE_PERSISTENCE_SNAPSHOT_RETENTION") {
            self.retention = Some(retention);
        }

        if let Some(compression) = env_value("KIRI_STORAGE_PERSISTENCE_SNAPSHOT_COMPRESSION") {
            self.compression = Some(compression);
        }

        if let Some(compression_level) =
            env_value("KIRI_STORAGE_PERSISTENCE_SNAPSHOT_COMPRESSION_LEVEL")
        {
            self.compression_level = Some(compression_level);
        }

        if let Some(verify_checksum) =
            env_value("KIRI_STORAGE_PERSISTENCE_SNAPSHOT_VERIFY_CHECKSUM")
        {
            self.verify_checksum = Some(verify_checksum);
        }

        self
    }

    pub fn enabled(&self) -> bool {
        self.enabled.unwrap_or(Self::DEFAULT_ENABLED)
    }

    pub fn interval(&self) -> Duration {
        self.interval.unwrap_or(Self::DEFAULT_INTERVAL)
    }

    pub fn min_changes(&self) -> u64 {
        self.min_changes.unwrap_or(Self::DEFAULT_MIN_CHANGES)
    }

    pub fn on_shutdown(&self) -> bool {
        self.on_shutdown.unwrap_or(Self::DEFAULT_ON_SHUTDOWN)
    }

    pub fn retention(&self) -> u32 {
        self.retention.unwrap_or(Self::DEFAULT_RETENTION)
    }

    pub fn compression(&self) -> Compression {
        self.compression.unwrap_or(Self::DEFAULT_COMPRESSION)
    }

    pub fn compression_level(&self) -> u8 {
        self.compression_level
            .unwrap_or(Self::DEFAULT_COMPRESSION_LEVEL)
    }

    pub fn verify_checksum(&self) -> bool {
        self.verify_checksum
            .unwrap_or(Self::DEFAULT_VERIFY_CHECKSUM)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct AofConfig {
    /// Whether to enable the Append-Only File.
    enabled: Option<bool>,

    /// Controls when pending writes are synchronized to disk.
    sync_policy: Option<SyncPolicy>,

    /// How frequently pending writes are synchronized to disk.
    ///
    /// Only applicable when sync_policy=periodic.
    #[serde(default, with = "humantime_serde")]
    sync_interval: Option<Duration>,

    /// Maximum amount of buffered data before flushing to the OS.
    buffer_size: Option<ByteSize>,

    /// Whether to automatically rewrite the AOF.
    auto_rewrite: Option<bool>,

    /// Minimum file size required to trigger an automatic rewrite.
    rewrite_min_size: Option<ByteSize>,

    /// Percentage of growth since the previous rewrite required to trigger a new rewrite.
    ///
    /// A value of 100 means the file has doubled.
    rewrite_growth_ratio: Option<u32>,

    /// Whether to synchronize pending writes during graceful shutdown.
    sync_on_shutdown: Option<bool>,
}

impl AofConfig {
    const DEFAULT_ENABLED: bool = false;
    const DEFAULT_SYNC_POLICY: SyncPolicy = SyncPolicy::Periodic;
    const DEFAULT_SYNC_INTERVAL: Duration = Duration::from_secs(1);
    const DEFAULT_BUFFER_SIZE: ByteSize = ByteSize::mib(4);
    const DEFAULT_AUTO_REWRITE: bool = true;
    const DEFAULT_REWRITE_MIN_SIZE: ByteSize = ByteSize::mib(64);
    const DEFAULT_REWRITE_GROWTH_RATIO: u32 = 100;
    const DEFAULT_SYNC_ON_SHUTDOWN: bool = true;

    fn apply_env_vars(mut self) -> Self {
        if let Some(enabled) = env_value("KIRI_STORAGE_PERSISTENCE_AOF_ENABLED") {
            self.enabled = Some(enabled);
        }

        if let Some(sync_policy) = env_value("KIRI_STORAGE_PERSISTENCE_AOF_SYNC_POLICY") {
            self.sync_policy = Some(sync_policy);
        }

        if let Some(sync_interval) = env_duration("KIRI_STORAGE_PERSISTENCE_AOF_SYNC_INTERVAL") {
            self.sync_interval = Some(sync_interval);
        }

        if let Some(buffer_size) = env_value("KIRI_STORAGE_PERSISTENCE_AOF_BUFFER_SIZE") {
            self.buffer_size = Some(buffer_size);
        }

        if let Some(auto_rewrite) = env_value("KIRI_STORAGE_PERSISTENCE_AOF_AUTO_REWRITE") {
            self.auto_rewrite = Some(auto_rewrite);
        }

        if let Some(rewrite_min_size) = env_value("KIRI_STORAGE_PERSISTENCE_AOF_REWRITE_MIN_SIZE") {
            self.rewrite_min_size = Some(rewrite_min_size);
        }

        if let Some(rewrite_growth_ratio) =
            env_value("KIRI_STORAGE_PERSISTENCE_AOF_REWRITE_GROWTH_RATIO")
        {
            self.rewrite_growth_ratio = Some(rewrite_growth_ratio);
        }

        if let Some(sync_on_shutdown) = env_value("KIRI_STORAGE_PERSISTENCE_AOF_SYNC_ON_SHUTDOWN") {
            self.sync_on_shutdown = Some(sync_on_shutdown);
        }

        self
    }

    pub fn enabled(&self) -> bool {
        self.enabled.unwrap_or(Self::DEFAULT_ENABLED)
    }

    pub fn sync_policy(&self) -> SyncPolicy {
        self.sync_policy.unwrap_or(Self::DEFAULT_SYNC_POLICY)
    }

    pub fn sync_interval(&self) -> Duration {
        self.sync_interval.unwrap_or(Self::DEFAULT_SYNC_INTERVAL)
    }

    pub fn buffer_size(&self) -> ByteSize {
        self.buffer_size.unwrap_or(Self::DEFAULT_BUFFER_SIZE)
    }

    pub fn auto_rewrite(&self) -> bool {
        self.auto_rewrite.unwrap_or(Self::DEFAULT_AUTO_REWRITE)
    }

    pub fn rewrite_min_size(&self) -> ByteSize {
        self.rewrite_min_size
            .unwrap_or(Self::DEFAULT_REWRITE_MIN_SIZE)
    }

    pub fn rewrite_growth_ratio(&self) -> u32 {
        self.rewrite_growth_ratio
            .unwrap_or(Self::DEFAULT_REWRITE_GROWTH_RATIO)
    }

    pub fn sync_on_shutdown(&self) -> bool {
        self.sync_on_shutdown
            .unwrap_or(Self::DEFAULT_SYNC_ON_SHUTDOWN)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct VectorConfig {
    /// Maximum number of dimensions allowed in a single vector.
    max_dimensions: Option<u32>,

    /// Maximum number of results returned by a similarity search.
    max_results: Option<u32>,

    /// Maximum number of concurrent similarity searches.
    ///
    /// 0 for automatic selection based on available CPU threads.
    max_concurrent_searches: Option<u32>,

    /// Maximum amount of time allowed for a similarity search.
    #[serde(default, with = "humantime_serde")]
    search_timeout: Option<Duration>,

    /// Default index algorithm.
    default_algorithm: Option<VectorAlgorithm>,

    /// Default similarity metric.
    default_metric: Option<VectorMetric>,

    /// Default numerical representation of vector components.
    default_dtype: Option<VectorDtype>,

    /// Batch size and parallelization threshold for exhaustive vector searches.
    #[serde(deserialize_with = "deserialize_section")]
    flat: FlatConfig,

    /// Graph connectivity, candidate list sizes, and rebuild threshold for HNSW indexes.
    #[serde(deserialize_with = "deserialize_section")]
    hnsw: HnswConfig,
}

impl VectorConfig {
    const DEFAULT_MAX_DIMENSIONS: u32 = 65536;
    const DEFAULT_MAX_RESULTS: u32 = 1000;
    const DEFAULT_MAX_CONCURRENT_SEARCHES: u32 = 0;
    const DEFAULT_SEARCH_TIMEOUT: Duration = Duration::from_secs(5);
    const DEFAULT_DEFAULT_ALGORITHM: VectorAlgorithm = VectorAlgorithm::Flat;
    const DEFAULT_DEFAULT_METRIC: VectorMetric = VectorMetric::Cosine;
    const DEFAULT_DEFAULT_DTYPE: VectorDtype = VectorDtype::F32;

    fn apply_env_vars(mut self) -> Self {
        if let Some(max_dimensions) = env_value("KIRI_STORAGE_VECTOR_MAX_DIMENSIONS") {
            self.max_dimensions = Some(max_dimensions);
        }

        if let Some(max_results) = env_value("KIRI_STORAGE_VECTOR_MAX_RESULTS") {
            self.max_results = Some(max_results);
        }

        if let Some(max_concurrent_searches) =
            env_value("KIRI_STORAGE_VECTOR_MAX_CONCURRENT_SEARCHES")
        {
            self.max_concurrent_searches = Some(max_concurrent_searches);
        }

        if let Some(search_timeout) = env_duration("KIRI_STORAGE_VECTOR_SEARCH_TIMEOUT") {
            self.search_timeout = Some(search_timeout);
        }

        if let Some(default_algorithm) = env_value("KIRI_STORAGE_VECTOR_DEFAULT_ALGORITHM") {
            self.default_algorithm = Some(default_algorithm);
        }

        if let Some(default_metric) = env_value("KIRI_STORAGE_VECTOR_DEFAULT_METRIC") {
            self.default_metric = Some(default_metric);
        }

        if let Some(default_dtype) = env_value("KIRI_STORAGE_VECTOR_DEFAULT_DTYPE") {
            self.default_dtype = Some(default_dtype);
        }

        self.flat = self.flat.apply_env_vars();
        self.hnsw = self.hnsw.apply_env_vars();

        self
    }

    pub fn max_dimensions(&self) -> u32 {
        self.max_dimensions.unwrap_or(Self::DEFAULT_MAX_DIMENSIONS)
    }

    pub fn max_results(&self) -> u32 {
        self.max_results.unwrap_or(Self::DEFAULT_MAX_RESULTS)
    }

    pub fn max_concurrent_searches(&self) -> u32 {
        self.max_concurrent_searches
            .unwrap_or(Self::DEFAULT_MAX_CONCURRENT_SEARCHES)
    }

    pub fn search_timeout(&self) -> Duration {
        self.search_timeout.unwrap_or(Self::DEFAULT_SEARCH_TIMEOUT)
    }

    pub fn default_algorithm(&self) -> VectorAlgorithm {
        self.default_algorithm
            .unwrap_or(Self::DEFAULT_DEFAULT_ALGORITHM)
    }

    pub fn default_metric(&self) -> VectorMetric {
        self.default_metric.unwrap_or(Self::DEFAULT_DEFAULT_METRIC)
    }

    pub fn default_dtype(&self) -> VectorDtype {
        self.default_dtype.unwrap_or(Self::DEFAULT_DEFAULT_DTYPE)
    }

    pub fn flat(&self) -> &FlatConfig {
        &self.flat
    }

    pub fn hnsw(&self) -> &HnswConfig {
        &self.hnsw
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct FlatConfig {
    /// Minimum number of vectors required to parallelize a search.
    parallel_threshold: Option<u32>,

    /// Number of vectors processed per batch.
    batch_size: Option<u32>,
}

impl FlatConfig {
    const DEFAULT_PARALLEL_THRESHOLD: u32 = 10000;
    const DEFAULT_BATCH_SIZE: u32 = 256;

    fn apply_env_vars(mut self) -> Self {
        if let Some(parallel_threshold) = env_value("KIRI_STORAGE_VECTOR_FLAT_PARALLEL_THRESHOLD") {
            self.parallel_threshold = Some(parallel_threshold);
        }

        if let Some(batch_size) = env_value("KIRI_STORAGE_VECTOR_FLAT_BATCH_SIZE") {
            self.batch_size = Some(batch_size);
        }

        self
    }

    pub fn parallel_threshold(&self) -> u32 {
        self.parallel_threshold
            .unwrap_or(Self::DEFAULT_PARALLEL_THRESHOLD)
    }

    pub fn batch_size(&self) -> u32 {
        self.batch_size.unwrap_or(Self::DEFAULT_BATCH_SIZE)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct HnswConfig {
    /// Connectivity parameter controlling graph density.
    ///
    /// Higher values improve recall at the cost of memory.
    m: Option<u32>,

    /// Size of the candidate list used during index construction.
    ///
    /// Higher values improve index quality at the cost of insertion time.
    ef_construction: Option<u32>,

    /// Default size of the candidate list used during searches.
    ///
    /// Higher values improve recall at the cost of search latency.
    ef_search: Option<u32>,

    /// Percentage of deleted nodes that triggers an index rebuild.
    rebuild_threshold: Option<u8>,
}

impl HnswConfig {
    const DEFAULT_M: u32 = 16;
    const DEFAULT_EF_CONSTRUCTION: u32 = 200;
    const DEFAULT_EF_SEARCH: u32 = 64;
    const DEFAULT_REBUILD_THRESHOLD: u8 = 20;

    fn apply_env_vars(mut self) -> Self {
        if let Some(m) = env_value("KIRI_STORAGE_VECTOR_HNSW_M") {
            self.m = Some(m);
        }

        if let Some(ef_construction) = env_value("KIRI_STORAGE_VECTOR_HNSW_EF_CONSTRUCTION") {
            self.ef_construction = Some(ef_construction);
        }

        if let Some(ef_search) = env_value("KIRI_STORAGE_VECTOR_HNSW_EF_SEARCH") {
            self.ef_search = Some(ef_search);
        }

        if let Some(rebuild_threshold) = env_value("KIRI_STORAGE_VECTOR_HNSW_REBUILD_THRESHOLD") {
            self.rebuild_threshold = Some(rebuild_threshold);
        }

        self
    }

    pub fn m(&self) -> u32 {
        self.m.unwrap_or(Self::DEFAULT_M)
    }

    pub fn ef_construction(&self) -> u32 {
        self.ef_construction
            .unwrap_or(Self::DEFAULT_EF_CONSTRUCTION)
    }

    pub fn ef_search(&self) -> u32 {
        self.ef_search.unwrap_or(Self::DEFAULT_EF_SEARCH)
    }

    pub fn rebuild_threshold(&self) -> u8 {
        self.rebuild_threshold
            .unwrap_or(Self::DEFAULT_REBUILD_THRESHOLD)
    }
}
