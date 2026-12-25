//! HTTPS 요청의 공통 설정. 암호화와 인증서는 Windows 것을 쓴다.

use std::time::Duration;

use ureq::{
    Agent,
    tls::{RootCerts, TlsConfig, TlsProvider},
};

/// 이 PC에 띄운 시험용 서버의 주소.
pub(crate) fn is_local(url: &str) -> bool {
    url.starts_with("http://127.0.0.1:")
}

/// 시험용 서버가 아니면 https만 쓴다.
pub(crate) fn agent(url: &str, redirects: u32) -> Agent {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    Agent::config_builder()
        .tls_config(tls)
        .https_only(!is_local(url))
        .max_redirects(redirects)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(120)))
        .timeout_per_read(Some(Duration::from_secs(60)))
        .build()
        .new_agent()
}
