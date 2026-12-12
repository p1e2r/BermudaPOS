//! Kasir core: everything except the window.
pub mod export;
pub mod i18n;
pub mod model;
pub mod money;
pub mod payments;
pub mod printer;
pub mod receipt;
pub mod remote;
pub mod tunnel;
pub mod store;
pub mod updater;

// Cap'n Proto messages of Cloudflare's tunnel protocol (generated Rust).
#[allow(clippy::all, dead_code, unused_parens, unused_imports)]
#[path = "cfgen/tunnelrpc_capnp.rs"]
pub(crate) mod tunnelrpc_capnp;
#[allow(clippy::all, dead_code, unused_parens, unused_imports)]
#[path = "cfgen/quic_metadata_protocol_capnp.rs"]
pub(crate) mod quic_metadata_protocol_capnp;
