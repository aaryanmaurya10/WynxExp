use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::{FileMatch, IndexStats, SearchQuery};

/// Named Pipe endpoint hosted by `wynx-service` and consumed by unprivileged clients.
pub const PIPE_NAME: &str = r"\\.\pipe\wynxexp-indexer";

/// Hard upper bound on a single IPC frame (32 MiB) to prevent OOM on malformed headers.
const MAX_FRAME_BYTES: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum IpcRequest {
    Ping,
    GetStats,
    Search(SearchQuery),
    TriggerRescan { drive: Option<char> },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum IpcResponse {
    Pong {
        version: String,
        pid: u32,
    },
    Stats(IndexStats),
    SearchResults {
        elapsed_us: u64,
        total_candidates: usize,
        matches: Vec<FileMatch>,
    },
    RescanStarted,
    Error(String),
}

/// Writes a length-prefixed `bincode` frame to an async stream.
pub async fn write_frame<W, T>(writer: &mut W, msg: &T) -> Result<()>
where
    W: AsyncWrite + Unpin,
    T: Serialize,
{
    let payload = bincode::serialize(msg).context("failed to serialize IPC message")?;
    if payload.len() > MAX_FRAME_BYTES {
        bail!("IPC payload exceeds max frame size: {} bytes", payload.len());
    }
    let len = u32::try_from(payload.len()).context("payload length overflows u32")?;
    writer.write_all(&len.to_le_bytes()).await?;
    writer.write_all(&payload).await?;
    writer.flush().await?;
    Ok(())
}

/// Reads a length-prefixed `bincode` frame from an async stream.
/// Returns `Ok(None)` on clean EOF before the length header.
pub async fn read_frame<R, T>(reader: &mut R) -> Result<Option<T>>
where
    R: AsyncRead + Unpin,
    T: for<'de> Deserialize<'de>,
{
    let mut len_buf = [0u8; 4];
    match reader.read_exact(&mut len_buf).await {
        Ok(_) => {}
        Err(err) if err.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(err) => return Err(err).context("failed to read IPC frame length"),
    }

    let len = u32::from_le_bytes(len_buf) as usize;
    if len == 0 || len > MAX_FRAME_BYTES {
        bail!("invalid IPC frame size: {len} bytes");
    }

    let mut payload = vec![0u8; len];
    reader
        .read_exact(&mut payload)
        .await
        .context("failed to read IPC frame payload")?;
    let decoded = bincode::deserialize(&payload).context("failed to deserialize IPC payload")?;
    Ok(Some(decoded))
}
