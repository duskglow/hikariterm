//! Splits a streamed HTTP body into lines, for SSE and NDJSON.

use futures_util::StreamExt;

use crate::LlmError;

/// Calls `on_line` for each complete line (without the line ending) of the
/// response body. Returns `Ok(false)` early if `on_line` returns `false`.
pub(crate) async fn for_each_line(
    resp: reqwest::Response,
    mut on_line: impl FnMut(&str) -> Result<bool, LlmError>,
) -> Result<(), LlmError> {
    let mut stream = resp.bytes_stream();
    let mut buf: Vec<u8> = Vec::new();
    while let Some(chunk) = stream.next().await {
        buf.extend_from_slice(&chunk?);
        while let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = buf.drain(..=pos).collect();
            let text = String::from_utf8_lossy(&line);
            if !on_line(text.trim_end_matches(['\n', '\r']))? {
                return Ok(());
            }
        }
    }
    if !buf.is_empty() {
        let text = String::from_utf8_lossy(&buf).into_owned();
        on_line(text.trim_end_matches('\r'))?;
    }
    Ok(())
}
