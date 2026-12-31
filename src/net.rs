//! Our own connections to the web: the download of the browser, and the questions to an AI.

use crate::{Error, Result};
use reqwest::{Certificate, Client, ClientBuilder};

/// The certificates that all browsers trust. Small Linux images have none of their own, and version 1 got these from Node.
pub use webpki_root_certs::TLS_SERVER_ROOT_CERTS as USUAL;

/// The same for a `reqwest` client
pub fn usual() -> impl Iterator<Item = Certificate> {
    USUAL.iter().filter_map(|one| Certificate::from_der(one).ok())
}

/// A client for the web. What this computer trusts counts, and only if it trusts nobody, the usual certificates do.
pub fn client(how: impl Fn() -> ClientBuilder) -> Result<Client> {
    let made = how().build().or_else(|_| how().tls_certs_merge(usual()).build());
    made.map_err(|e| Error::new(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usual_certificates_are_enough_for_a_client() {
        assert!(usual().count() > 100, "{}", usual().count());
        client(|| Client::builder().tls_certs_only(usual())).unwrap();
    }
}
