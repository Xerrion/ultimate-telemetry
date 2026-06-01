//! Datagram source abstraction for the F1 25 adapter.
//!
//! The adapter is generic over this trait so the parsing/dispatch loop can be
//! exercised under tokio's paused clock with a scripted byte source. The real
//! implementation owns a UDP socket; tests use an in-memory queue.

use std::io;

use async_trait::async_trait;
use tokio::net::UdpSocket;

/// Source of UDP-shaped datagrams. `recv` writes into `buf` and returns the
/// number of bytes written. Errors are surfaced verbatim - the adapter decides
/// whether to treat them as transient or terminal.
#[async_trait]
pub(crate) trait PacketSource: Send {
    async fn recv(&mut self, buf: &mut [u8]) -> io::Result<usize>;
}

pub(crate) struct UdpPacketSource {
    socket: UdpSocket,
}

impl UdpPacketSource {
    pub(crate) fn new(socket: UdpSocket) -> Self {
        Self { socket }
    }
}

#[async_trait]
impl PacketSource for UdpPacketSource {
    async fn recv(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.socket.recv(buf).await
    }
}

#[cfg(test)]
pub(crate) struct VecPacketSource {
    queue: std::collections::VecDeque<Vec<u8>>,
}

#[cfg(test)]
impl VecPacketSource {
    pub(crate) fn new(packets: Vec<Vec<u8>>) -> Self {
        Self {
            queue: packets.into_iter().collect(),
        }
    }
}

#[cfg(test)]
#[async_trait]
impl PacketSource for VecPacketSource {
    async fn recv(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self.queue.pop_front() {
            Some(pkt) => {
                let n = pkt.len().min(buf.len());
                buf[..n].copy_from_slice(&pkt[..n]);
                Ok(n)
            }
            // Park forever so the adapter loop only exits via cancellation,
            // mirroring real UDP semantics where `recv` blocks until a
            // datagram arrives.
            None => std::future::pending().await,
        }
    }
}
