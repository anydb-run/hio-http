//! Client builder, policy configuration and TLS setup.

#[cfg(feature = "tls")]
#[expect(
  clippy::disallowed_types,
  reason = "rustls requires Arc for shared TLS config"
)]
use std::sync::Arc;
use std::{
  cell::{Cell, RefCell},
  rc::Rc,
  time::Duration,
};

#[cfg(feature = "tls")]
use hio_buf::BufPool;
use hio_dns::{DnsCfg, Resolver, load_system_cfg};
use hio_exec::{ReclaimSlot, SystemClock};
use hio_net::NetCore;
#[cfg(feature = "tls")]
use hio_tls::{SecretExtract, TlsConnector, TlsError};
use hio_trait::Clock;
#[cfg(feature = "tls")]
use rustls::{ClientConfig, RootCertStore, crypto::CryptoProvider, pki_types::CertificateDer};
#[cfg(feature = "tls")]
use rustls_graviola_quic::default_provider;
#[cfg(feature = "tls")]
use webpki_roots::TLS_SERVER_ROOTS;

use super::{
  AlpnPolicy, Client, ClientCore, DEFAULT_MAX_DECOMPRESS_LEN, ReqDriver, h2_pool::H2Site,
};
#[cfg(feature = "tls")]
use crate::error::ReqError;
use crate::{
  error::Result,
  pool::{ConnPool, PoolCfg},
};

/// Immutable client policy.
#[derive(Debug, Clone)]
pub(super) struct ClientCfg {
  /// Default request deadline.
  pub(super) timeout: Option<Duration>,
  /// Default per-read idle timeout during response reception.
  pub(super) read_timeout: Option<Duration>,
  /// Maximum redirects followed by one request.
  pub(super) max_redirect: u32,
  /// ALPN preference.
  pub(super) alpn: AlpnPolicy,
  /// Whether to advertise and decode response content codings.
  pub(super) auto_decompress: bool,
  /// Largest decoded response body, independent of the server body limit.
  pub(super) max_decompress_len: usize,
}

/// Builder of one [`Client`].
pub struct ClientBuilder<D: ReqDriver, C: Clock + 'static = SystemClock> {
  /// Network core, which owns the shared driver handle.
  core: NetCore<D>,
  /// Request policy.
  cfg: ClientCfg,
  /// Idle-connection policy.
  pool_cfg: PoolCfg,
  /// Optional resolver replacing the default one.
  resolver: Option<Resolver<D>>,
  /// Clock that stamps idle connections.
  clock: Rc<C>,
  #[cfg(feature = "tls")]
  /// Optional rustls configuration supplied by the caller.
  tls_cfg: Option<ClientConfig>,
  #[cfg(feature = "tls")]
  /// Extra trust anchors added to a default configuration.
  root_li: Vec<CertificateDer<'static>>,
}

impl<D: ReqDriver> ClientBuilder<D, SystemClock> {
  /// Starts a builder over `driver`.
  pub fn new(driver: Rc<D>) -> Self {
    let core = NetCore::new(driver);
    Self {
      core,
      cfg: ClientCfg {
        timeout: None,
        read_timeout: None,
        max_redirect: 5,
        alpn: AlpnPolicy::Auto,
        auto_decompress: true,
        max_decompress_len: DEFAULT_MAX_DECOMPRESS_LEN,
      },
      pool_cfg: PoolCfg::new(),
      resolver: None,
      clock: Rc::new(SystemClock::new()),
      #[cfg(feature = "tls")]
      tls_cfg: None,
      #[cfg(feature = "tls")]
      root_li: Vec::new(),
    }
  }
}

impl<D: ReqDriver, C: Clock + 'static> ClientBuilder<D, C> {
  /// Sets the default request deadline.
  pub fn with_timeout(mut self, timeout: Duration) -> Self {
    self.cfg.timeout = Some(timeout);
    self
  }

  /// Sets the default per-read idle timeout for TLS handshakes, response headers
  /// and body chunks.
  ///
  /// Defaults to `None` (wait without an idle limit). During response streaming,
  /// each arriving chunk or frame resets the timer.
  pub fn with_read_timeout(mut self, timeout: Duration) -> Self {
    self.cfg.read_timeout = Some(timeout);
    self
  }

  /// Replaces the idle-connection policy.
  pub fn with_pool_cfg(mut self, cfg: PoolCfg) -> Self {
    self.pool_cfg = cfg;
    self
  }

  /// Sets the ALPN preference.
  pub fn with_alpn(mut self, alpn: AlpnPolicy) -> Self {
    self.cfg.alpn = alpn;
    self
  }

  /// Sets how many redirects one request may follow.
  pub fn with_max_redirect(mut self, cnt: u32) -> Self {
    self.cfg.max_redirect = cnt;
    self
  }

  /// Enables or disables automatic `Accept-Encoding` advertisement and
  /// response content decoding.
  ///
  /// Disabling it keeps the raw compressed bytes for a proxy or a transparent
  /// forwarder that passes the field through untouched.
  ///
  /// With decoding on, body accessors return plaintext while the response
  /// fields keep their wire values: `content-encoding` still names the coding
  /// the peer applied and `content-length` the compressed size, so a caller
  /// that needs the identity length must measure the decoded body.
  pub fn with_auto_decompress(mut self, auto: bool) -> Self {
    self.cfg.auto_decompress = auto;
    self
  }

  /// Caps the decoded response body.
  ///
  /// The limit is independent of the server-side body cap and bounds both a
  /// decompression bomb and the working memory an intermediate coding layer
  /// may use. Defaults to 64 MiB.
  pub fn with_max_decompress_len(mut self, max: usize) -> Self {
    self.cfg.max_decompress_len = max;
    self
  }

  /// Replaces the default resolver.
  pub fn with_resolver(mut self, resolver: Resolver<D>) -> Self {
    self.resolver = Some(resolver);
    self
  }

  /// Replaces the clock that stamps idle connections.
  ///
  /// A deterministic test passes the mock driver here so idle expiry follows
  /// the simulated timeline. The clock stays a generic parameter, so reading it
  /// never crosses a dynamic dispatch.
  pub fn with_clock<C2: Clock + 'static>(self, clock: Rc<C2>) -> ClientBuilder<D, C2> {
    let Self {
      core,
      cfg,
      pool_cfg,
      resolver,
      #[cfg(feature = "tls")]
      tls_cfg,
      #[cfg(feature = "tls")]
      root_li,
      clock: _,
    } = self;
    ClientBuilder {
      core,
      cfg,
      pool_cfg,
      resolver,
      clock,
      #[cfg(feature = "tls")]
      tls_cfg,
      #[cfg(feature = "tls")]
      root_li,
    }
  }

  /// Uses a caller-built rustls configuration.
  ///
  /// [`Self::build`] still overrides `alpn_protocols` from the policy and
  /// enables traffic-secret extraction.
  #[cfg(feature = "tls")]
  pub fn with_tls_cfg(mut self, cfg: ClientConfig) -> Self {
    self.tls_cfg = Some(cfg);
    self
  }

  /// Adds one DER-encoded trust anchor on top of the built-in Mozilla roots.
  ///
  /// Added anchors are ignored when [`Self::with_tls_cfg`] supplies a complete
  /// configuration, because that configuration already owns its root store.
  #[cfg(feature = "tls")]
  pub fn with_root_cert(mut self, der: Vec<u8>) -> Self {
    self.root_li.push(CertificateDer::from(der));
    self
  }

  /// Builds the client.
  ///
  /// # Errors
  ///
  /// Returns a TLS configuration failure.
  pub fn build(self) -> Result<Client<D, C>> {
    let resolver = self.resolver.unwrap_or_else(|| {
      let mut cfg = DnsCfg::new();
      load_system_cfg(&mut cfg);
      Resolver::new(self.core.clone(), cfg)
    });
    // The arena pool of the network core backs the TLS and file buffers, so
    // their blocks are returned by the same 1 Hz reclaim tick as the connection
    // buffers.
    #[cfg(feature = "tls")]
    let tls = build_tls(
      self.tls_cfg,
      self.root_li,
      self.cfg.alpn,
      self.core.shared_pool(),
    )?;
    let core = Rc::new(ClientCore {
      core: self.core,
      resolver,
      h1_pool: ConnPool::with_cfg(self.pool_cfg),
      h2_site: RefCell::new(H2Site::new()),
      cfg: self.cfg,
      clock: self.clock,
      #[cfg(feature = "tls")]
      tls,
      sweep: ReclaimSlot::new(),
      hook_ready: Cell::new(false),
    });
    core.register_sweep();
    Ok(Client { core })
  }
}

/// Builds the connector from the caller configuration or from the trust anchors.
#[cfg(feature = "tls")]
#[expect(
  clippy::disallowed_types,
  reason = "rustls requires Arc for shared TLS config"
)]
fn build_tls(
  user_cfg: Option<ClientConfig>,
  root_li: Vec<CertificateDer<'static>>,
  policy: AlpnPolicy,
  pool: Rc<BufPool>,
) -> Result<TlsConnector> {
  let mut cfg = match user_cfg {
    Some(cfg) => cfg,
    None => {
      let mut store = RootCertStore::empty();
      store.extend(TLS_SERVER_ROOTS.iter().cloned());
      for der in root_li {
        store
          .add(der)
          .map_err(|_| ReqError::InvalidUrl("invalid TLS trust anchor"))?;
      }
      let provider = CryptoProvider::get_default()
        .cloned()
        .unwrap_or_else(|| Arc::new(default_provider()));
      ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(TlsError::from)?
        .with_root_certificates(store)
        .with_no_client_auth()
    }
  };
  apply_tls_policy(&mut cfg, policy);
  Ok(TlsConnector::new(Arc::new(cfg), pool))
}

/// Applies the ALPN policy and secret extraction to `cfg`.
#[cfg(feature = "tls")]
fn apply_tls_policy(cfg: &mut ClientConfig, policy: AlpnPolicy) {
  cfg.alpn_protocols = match policy {
    AlpnPolicy::Http1Only => vec![b"http/1.1".to_vec()],
    AlpnPolicy::Auto => vec![b"h2".to_vec(), b"http/1.1".to_vec()],
    AlpnPolicy::H2PriorKnowledge => vec![b"h2".to_vec()],
  };
  cfg.enable_secret_extraction();
}
