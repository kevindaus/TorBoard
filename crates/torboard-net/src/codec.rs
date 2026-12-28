use crate::{MAX_CARD, MAX_FETCH, MAX_REQUEST, MAX_SYNC};
use futures::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use libp2p::{StreamProtocol, request_response};
use std::io;

pub const CARD: StreamProtocol = StreamProtocol::new("/torboard/card/1");
pub const SYNC: StreamProtocol = StreamProtocol::new("/torboard/sync/1");
pub const FETCH: StreamProtocol = StreamProtocol::new("/torboard/fetch/1");

/// One message each way. The sender closes its side to mark the end, and a
/// message over the limit is refused without reading the rest.
#[derive(Clone, Default)]
pub struct Bytes;

async fn read<T: AsyncRead + Unpin + Send>(io: &mut T, max: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    io.take(max as u64 + 1).read_to_end(&mut bytes).await?;
    if bytes.len() > max {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "message too large"));
    }
    Ok(bytes)
}

impl request_response::Codec for Bytes {
    type Protocol = StreamProtocol;
    type Request = Vec<u8>;
    type Response = Vec<u8>;

    async fn read_request<T: AsyncRead + Unpin + Send>(
        &mut self,
        _: &StreamProtocol,
        io: &mut T,
    ) -> io::Result<Vec<u8>> {
        read(io, MAX_REQUEST).await
    }

    async fn read_response<T: AsyncRead + Unpin + Send>(
        &mut self,
        protocol: &StreamProtocol,
        io: &mut T,
    ) -> io::Result<Vec<u8>> {
        let max = match protocol {
            p if *p == CARD => MAX_CARD,
            p if *p == SYNC => MAX_SYNC,
            _ => MAX_FETCH,
        };
        read(io, max).await
    }

    async fn write_request<T: AsyncWrite + Unpin + Send>(
        &mut self,
        _: &StreamProtocol,
        io: &mut T,
        bytes: Vec<u8>,
    ) -> io::Result<()> {
        io.write_all(&bytes).await?;
        io.close().await
    }

    async fn write_response<T: AsyncWrite + Unpin + Send>(
        &mut self,
        _: &StreamProtocol,
        io: &mut T,
        bytes: Vec<u8>,
    ) -> io::Result<()> {
        io.write_all(&bytes).await?;
        io.close().await
    }
}
