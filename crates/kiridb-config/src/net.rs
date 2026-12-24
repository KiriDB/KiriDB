use crate::util::{deserialize_section, env_duration, env_value};
use bytesize::ByteSize;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Deserialize)]
pub struct NetConfig {
    /// Address to which the main socket will be bound to.
    bind_addr: String,

    /// Port in which to serve the server.
    bind_port: u16,

    /// Maximum amount of connections that can be active at any given time.
    max_connections: Option<u32>,

    /// Maximum amount of connections a single IP can open.
    max_connections_per_ip: Option<u32>,

    /// Maximum amount of connections that can be waiting in the queue to be served.
    connection_backlog: Option<u32>,

    /// Amount of time that a connection can go without activity before being forcibly shutdown.
    #[serde(default, with = "humantime_serde")]
    idle_timeout: Option<Duration>,

    /// Amount of time after which a connection is forcibly shutdown while waiting for a read
    /// operation.
    #[serde(default, with = "humantime_serde")]
    read_timeout: Option<Duration>,

    /// Amount of time after which a connection is forcibly shutdown while waiting for a write
    /// operation.
    #[serde(default, with = "humantime_serde")]
    write_timeout: Option<Duration>,

    /// Amount of time after which a connection if forcibly shutdown during handshaking.
    #[serde(default, with = "humantime_serde")]
    handshake_timeout: Option<Duration>,

    /// Maximum amount of bytes in a single request (including pipelined).
    max_requests_size: Option<ByteSize>,

    /// Maximum amount of bytes in a single response (including pipelined).
    max_response_size: Option<ByteSize>,

    /// Configuration related to the TCP socket.
    #[serde(default, deserialize_with = "deserialize_section")]
    tcp: TcpConfig,

    /// Configuration related to the TLS security.
    #[serde(default, deserialize_with = "deserialize_section")]
    tls: TlsConfig,
}

impl NetConfig {
    const DEFAULT_MAX_CONNECTIONS: u32 = 64;
    const DEFAULT_MAX_CONNECTIONS_PER_IP: u32 = 16;
    const DEFAULT_CONNECTION_BACKLOG: u32 = 1024;
    const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_mins(5);
    const DEFAULT_READ_TIMEOUT: Duration = Duration::from_secs(30);
    const DEFAULT_WRITE_TIMEOUT: Duration = Duration::from_secs(30);
    const DEFAULT_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
    const DEFAULT_MAX_REQUEST_SIZE: ByteSize = ByteSize::mb(32);
    const DEFAULT_MAX_RESPONSE_SIZE: ByteSize = ByteSize::mb(256);

    /// Applies the environment variable configurations when these are made available.
    pub(super) fn apply_env_vars(mut self) -> Self {
        if let Some(bind_addr) = env_value("KIRI_NET_BIND_ADDR") {
            self.bind_addr = bind_addr;
        }

        if let Some(bind_port) = env_value("KIRI_NET_BIND_PORT") {
            self.bind_port = bind_port;
        }

        if let Some(max_connections) = env_value("KIRI_NET_MAX_CONNECTIONS") {
            self.max_connections = Some(max_connections);
        }

        if let Some(max_connections_per_ip) = env_value("KIRI_NET_MAX_CONNECTIONS_PER_IP") {
            self.max_connections_per_ip = Some(max_connections_per_ip);
        }

        if let Some(connection_backlog) = env_value("KIRI_NET_CONNECTION_BACKLOG") {
            self.connection_backlog = Some(connection_backlog);
        }

        if let Some(idle_timeout) = env_duration("KIRI_NET_IDLE_TIMEOUT") {
            self.idle_timeout = Some(idle_timeout);
        }

        if let Some(read_timeout) = env_duration("KIRI_NET_READ_TIMEOUT") {
            self.read_timeout = Some(read_timeout);
        }

        if let Some(write_timeout) = env_duration("KIRI_NET_WRITE_TIMEOUT") {
            self.write_timeout = Some(write_timeout);
        }

        if let Some(handshake_timeout) = env_duration("KIRI_NET_HANDSHAKE_TIMEOUT") {
            self.handshake_timeout = Some(handshake_timeout);
        }

        if let Some(max_request_size) = env_value("KIRI_NET_MAX_REQUEST_SIZE") {
            self.max_requests_size = Some(max_request_size);
        }

        if let Some(max_response_size) = env_value("KIRI_NET_MAX_RESPONSE_SIZE") {
            self.max_response_size = Some(max_response_size);
        }

        self.tcp = self.tcp.apply_env_vars();
        self.tls = self.tls.apply_env_vars();

        self
    }

    pub fn bind_addr(&self) -> &str {
        &self.bind_addr
    }

    pub fn bind_port(&self) -> u16 {
        self.bind_port
    }

    pub fn max_connections(&self) -> u32 {
        self.max_connections
            .unwrap_or(Self::DEFAULT_MAX_CONNECTIONS)
    }

    pub fn max_connections_per_ip(&self) -> u32 {
        self.max_connections_per_ip
            .unwrap_or(Self::DEFAULT_MAX_CONNECTIONS_PER_IP)
    }

    pub fn connection_backlog(&self) -> u32 {
        self.connection_backlog
            .unwrap_or(Self::DEFAULT_CONNECTION_BACKLOG)
    }

    pub fn idle_timeout(&self) -> Duration {
        self.idle_timeout.unwrap_or(Self::DEFAULT_IDLE_TIMEOUT)
    }

    pub fn read_timeout(&self) -> Duration {
        self.read_timeout.unwrap_or(Self::DEFAULT_READ_TIMEOUT)
    }

    pub fn write_timeout(&self) -> Duration {
        self.write_timeout.unwrap_or(Self::DEFAULT_WRITE_TIMEOUT)
    }

    pub fn handshake_timeout(&self) -> Duration {
        self.handshake_timeout
            .unwrap_or(Self::DEFAULT_HANDSHAKE_TIMEOUT)
    }

    pub fn max_request_size(&self) -> ByteSize {
        self.max_requests_size
            .unwrap_or(Self::DEFAULT_MAX_REQUEST_SIZE)
    }

    pub fn max_response_size(&self) -> ByteSize {
        self.max_response_size
            .unwrap_or(Self::DEFAULT_MAX_RESPONSE_SIZE)
    }

    pub fn tcp(&self) -> &TcpConfig {
        &self.tcp
    }

    pub fn tls(&self) -> &TlsConfig {
        &self.tls
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct TcpConfig {
    /// Enables the NO_DELAY socket flag.
    nodelay: bool,

    /// Enables server-side KEEPALIVE for connected clients.
    keepalive: bool,

    /// How long a connection must be idle before sending the first probe.
    #[serde(default, with = "humantime_serde")]
    keepalive_time: Option<Duration>,

    /// How long to wait between unanswered probes.
    #[serde(default, with = "humantime_serde")]
    keepalive_interval: Option<Duration>,

    /// How many unanswered probes to tolerate before dropping the connection.
    keepalive_retries: Option<u32>,

    /// Amount of bytes that the network receiver buffer will have.
    recv_buffer_size: Option<ByteSize>,

    /// Amount of bytes that the network send buffer will have.
    send_buffer_size: Option<ByteSize>,
}

impl TcpConfig {
    const DEFAULT_KEEPALIVE_TIME: Duration = Duration::from_secs(60);
    const DEFAULT_KEEPALIVE_INTERVAL: Duration = Duration::from_secs(10);
    const DEFAULT_KEEPALIVE_RETRIES: u32 = 3;
    const DEFAULT_RECV_BUFFER_SIZE: ByteSize = ByteSize::mib(1);
    const DEFAULT_SEND_BUFFER_SIZE: ByteSize = ByteSize::mib(2);

    /// Applies the environment variable configurations when these are made available.
    fn apply_env_vars(mut self) -> Self {
        if let Some(nodelay) = env_value("KIRI_NET_TCP_NODELAY") {
            self.nodelay = nodelay;
        }

        if let Some(keepalive) = env_value("KIRI_NET_TCP_KEEPALIVE") {
            self.keepalive = keepalive;
        }

        if let Some(keepalive_time) = env_duration("KIRI_NET_TCP_KEEPALIVE_TIME") {
            self.keepalive_time = Some(keepalive_time);
        }

        if let Some(keepalive_interval) = env_duration("KIRI_NET_TCP_KEEPALIVE_INTERVAL") {
            self.keepalive_interval = Some(keepalive_interval);
        }

        if let Some(keepalive_retries) = env_value("KIRI_NET_TCP_KEEPALIVE_RETRIES") {
            self.keepalive_retries = Some(keepalive_retries);
        }

        if let Some(recv_buffer_size) = env_value("KIRI_NET_TCP_RECV_BUFFER_SIZE") {
            self.recv_buffer_size = Some(recv_buffer_size);
        }

        if let Some(send_buffer_size) = env_value("KIRI_NET_TCP_SEND_BUFFER_SIZE") {
            self.send_buffer_size = Some(send_buffer_size);
        }

        self
    }

    pub fn nodelay(&self) -> bool {
        self.nodelay
    }

    pub fn keepalive(&self) -> bool {
        self.keepalive
    }

    pub fn keepalive_time(&self) -> Duration {
        self.keepalive_time.unwrap_or(Self::DEFAULT_KEEPALIVE_TIME)
    }

    pub fn keepalive_interval(&self) -> Duration {
        self.keepalive_interval
            .unwrap_or(Self::DEFAULT_KEEPALIVE_INTERVAL)
    }

    pub fn keepalive_retries(&self) -> u32 {
        self.keepalive_retries
            .unwrap_or(Self::DEFAULT_KEEPALIVE_RETRIES)
    }

    pub fn recv_buffer_size(&self) -> u64 {
        self.recv_buffer_size
            .unwrap_or(Self::DEFAULT_RECV_BUFFER_SIZE)
            .0
    }

    pub fn send_buffer_size(&self) -> u64 {
        self.send_buffer_size
            .unwrap_or(Self::DEFAULT_SEND_BUFFER_SIZE)
            .0
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct TlsConfig {
    /// Controls TLS enablement in the server. Off by default.
    enabled: bool,

    /// Path to the Certificate Authority responsible to issue server and client certificates.
    ca: Option<PathBuf>,

    /// Path to the server certificate.
    cert: Option<PathBuf>,

    /// Path to the server certificate key.
    key: Option<PathBuf>,

    /// If client mTLS authentication is required. Off by default.
    require_client_auth: bool,
}

impl TlsConfig {
    /// Applies the environment variable configurations when these are made available.
    fn apply_env_vars(mut self) -> Self {
        if let Some(enabled) = env_value("KIRI_NET_TLS_ENABLED") {
            self.enabled = enabled;
        }

        if let Some(ca) = env_value("KIRI_NET_TLS_CA") {
            self.ca = Some(ca);
        }

        if let Some(cert) = env_value("KIRI_NET_TLS_CERT") {
            self.cert = Some(cert);
        }

        if let Some(key) = env_value("KIRI_NET_TLS_KEY") {
            self.key = Some(key);
        }

        if let Some(require_client_auth) = env_value("KIRI_NET_TLS_REQUIRE_CLIENT_AUTH") {
            self.require_client_auth = require_client_auth;
        }

        self
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn ca(&self) -> &Path {
        if self.enabled && self.ca.is_none() {
            panic!("when TLS is enabled a CA is required");
        }

        self.ca.as_ref().unwrap()
    }

    pub fn cert(&self) -> &Path {
        if self.enabled && self.cert.is_none() {
            panic!("when TLS is enabled a Certificate is required");
        }

        self.cert.as_ref().unwrap()
    }

    pub fn key(&self) -> &Path {
        if self.enabled && self.key.is_none() {
            panic!("when TLS is enabled a Key is required");
        }

        self.key.as_ref().unwrap()
    }

    pub fn require_client_auth(&self) -> bool {
        self.require_client_auth
    }
}
