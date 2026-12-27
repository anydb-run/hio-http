//! HPACK codec and HTTP/2 multiplexer behaviour of `hio_req`.
//!
//! The transport is an in-memory full-duplex pipe and the peer drives frames by
//! hand, so ordering, flow control and cancellation are observed on the wire.
//! Every test runs unchanged under Miri's strict provenance.
//! Shared transport and wire fixtures live in `common`; each sibling covers one topic.

mod body;
mod cancel;
mod common;
mod concurrency;
mod connection;
mod flow_control;
mod head;
mod hpack;
mod multiplex;
