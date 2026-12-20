//! Splits a streamed HTTP body into lines, for SSE and NDJSON.

use futures_util::StreamExt;

use crate::LlmError;

const MAX_LINE_BYTES: usize = 8 * 1024 * 1024;

/// Calls `on_line` for each complete line (without the line ending) of the
/// response body. Returns `Ok(false)` early if `on_line` returns `false`.
pub(crate) async fn for_each_line(
    resp: reqwest::Response,
    mut on_line: impl FnMut(&str) -> Result<bool, LlmError>,
) -> Result<(), LlmError> {
    let mut stream = resp.bytes_stream();
    let mut buf: Vec<u8> = Vec::new();
    let mut scan_from: usize = 0;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        if buf.len().saturating_add(chunk.len()) > MAX_LINE_BYTES {
            return Err(LlmError::Protocol(
                "streamed response line exceeded maximum length".into(),
            ));
        }
        buf.extend_from_slice(&chunk);
        while let Some(rel) = buf[scan_from..].iter().position(|&b| b == b'\n') {
            let pos = scan_from + rel;
            let line: Vec<u8> = buf.drain(..=pos).collect();
            scan_from = 0;
            let text = String::from_utf8_lossy(&line);
            if !on_line(text.trim_end_matches(['\n', '\r']))? {
                return Ok(());
            }
        }
        scan_from = buf.len();
    }
    if !buf.is_empty() {
        let text = String::from_utf8_lossy(&buf).into_owned();
        on_line(text.trim_end_matches('\r'))?;
    }
    Ok(())
}
