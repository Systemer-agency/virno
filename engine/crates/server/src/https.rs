//! The outgoing HTTPS of the program: one configuration for every [`ureq::Agent`].
//!
//! ureq is built without a TLS provider of its own (`rustls-no-provider`), so an agent made with
//! `ureq::Agent::config_builder()` panics on its first `https` request. Every agent that may meet an
//! `https` address starts from [`agent_config`] instead.

use std::sync::Arc;

use ureq::config::ConfigBuilder;
use ureq::tls::TlsConfig;
use ureq::typestate::AgentScope;

/// The start of the configuration of an agent: rustls with the provider ring and the root
/// certificates of `webpki-roots`.
#[expect(
    deprecated,
    reason = "rustls 0.23.48 marks ring as deprecated for its lack of post-quantum key exchange; \
              aws-lc-rs would add a second C library to the build of every target"
)]
pub fn agent_config() -> ConfigBuilder<AgentScope> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    ureq::Agent::config_builder().tls_config(
        TlsConfig::builder()
            .unversioned_rustls_crypto_provider(provider)
            .build(),
    )
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::net::TcpListener;
    use std::time::Duration;

    use super::*;

    /// An `https` request starts a TLS handshake (record type 22, handshake) instead of the panic
    /// of ureq without a provider; the server hangs up, so the request ends in an error.
    #[test]
    fn an_https_request_starts_a_handshake() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut first = [0u8; 1];
            stream.read_exact(&mut first).unwrap();
            first[0]
        });
        let agent: ureq::Agent = agent_config()
            .timeout_global(Some(Duration::from_secs(30)))
            .build()
            .into();
        let answer = agent.get(format!("https://127.0.0.1:{port}/")).call();
        assert!(answer.is_err());
        assert_eq!(server.join().unwrap(), 22);
    }
}
