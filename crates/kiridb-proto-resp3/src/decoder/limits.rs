/// Inclusive per-command limits. Apply a separate receive-buffer limit to an entire pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodeLimits {
    /// Maximum number of bulk strings, including the command name. Defaults to 65,536.
    pub max_fields: usize,

    /// Maximum payload length in bytes, excluding the trailing CRLF. Defaults to 32 MB.
    pub max_bulk_len: usize,

    /// Maximum encoded command size, including headers and trailers. Defaults to 32 MB.
    pub max_command_len: usize,

    /// Maximum bytes in a length header, including its marker and excluding CRLF. Defaults to 32.
    pub max_header_len: usize,
}

impl Default for DecodeLimits {
    fn default() -> Self {
        // Match the default request byte budget in kiridb-config without depending on it.
        Self {
            max_fields: 65_536,
            max_bulk_len: 32_000_000,
            max_command_len: 32_000_000,
            max_header_len: 32,
        }
    }
}
