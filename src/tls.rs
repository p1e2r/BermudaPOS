//! TLS for everything that goes online (payments, updates, Cloudflare Tunnel):
//! rustls with RustCrypto's pure-Rust algorithms, so no C or assembly crypto
//! (ring, OpenSSL) and no dependence on the operating system's TLS.

use std::sync::Arc;

use rustls::crypto::CryptoProvider;

pub fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls_rustcrypto::provider())
}

/// Makes the pure-Rust provider the process default (libcfd uses the
/// default). Safe to call more than once.
pub fn init() {
    let _ = CryptoProvider::install_default(rustls_rustcrypto::provider());
}

/// TLS settings for ureq: rustls + pure-Rust crypto + Mozilla roots.
pub fn ureq_config() -> ureq::tls::TlsConfig {
    ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .unversioned_rustls_crypto_provider(provider())
        .build()
}

#[cfg(test)]
mod tests {
    /// Real HTTPS handshake with the pure-Rust provider. Set BPOS_TLS_TEST_URL
    /// (and optionally BPOS_EXTRA_CA to a PEM bundle, e.g. behind a proxy).
    #[test]
    #[ignore]
    fn live_https() {
        let url = std::env::var("BPOS_TLS_TEST_URL").unwrap_or_else(|_| "https://api.github.com/".into());
        let mut tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::Rustls).unversioned_rustls_crypto_provider(super::provider());
        if let Ok(path) = std::env::var("BPOS_EXTRA_CA") {
            let pem = std::fs::read(path).unwrap();
            let certs: Vec<_> = ureq::tls::parse_pem(&pem).filter_map(|p| match p {
                Ok(ureq::tls::PemItem::Certificate(c)) => Some(c),
                _ => None,
            }).collect();
            tls = tls.root_certs(ureq::tls::RootCerts::new_with_certs(&certs));
        }
        let agent: ureq::Agent = ureq::Agent::config_builder().tls_config(tls.build()).proxy(ureq::Proxy::try_from_env()).build().into();
        let r = agent.get(&url).header("User-Agent", "BermudaPOS-test").call().unwrap();
        eprintln!("status {}", r.status());
        assert!(r.status().as_u16() < 500);
    }
}
