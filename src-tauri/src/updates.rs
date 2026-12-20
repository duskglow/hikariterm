use std::sync::OnceLock;
use std::time::Duration;

use serde::{Deserialize, Serialize};

const MAX_MANIFEST_BYTES: usize = 256 * 1024;
const MAX_REDIRECTS: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseNotes {
    pub version: String,
    pub notes: String,
    pub pub_date: Option<String>,
}

#[derive(Deserialize)]
struct LatestManifest {
    version: String,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    pub_date: Option<String>,
}

fn http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        // Ensure rustls has the ring crypto provider installed.
        let _ = hikari_llm::http_client();
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(20))
            .user_agent(concat!("HikariTerm/", env!("CARGO_PKG_VERSION")))
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() >= MAX_REDIRECTS {
                    attempt.error("too many redirects")
                } else if attempt.url().scheme() != "https" {
                    attempt.error("refusing non-HTTPS redirect")
                } else {
                    attempt.follow()
                }
            }))
            .build()
            .expect("updates HTTP client")
    })
}

fn updater_endpoint(app: &tauri::AppHandle) -> Option<String> {
    if !cfg!(feature = "self-update") {
        return None;
    }
    let updater = app.config().plugins.0.get("updater")?;
    let endpoints = updater.get("endpoints")?.as_array()?;
    endpoints.iter().find_map(|v| {
        let raw = v.as_str()?.trim();
        let parsed = url::Url::parse(raw).ok()?;
        (parsed.scheme() == "https").then(|| raw.to_string())
    })
}

fn parse_manifest(bytes: &[u8]) -> Result<ReleaseNotes, String> {
    let manifest: LatestManifest =
        serde_json::from_slice(bytes).map_err(|e| format!("invalid latest.json: {e}"))?;
    let version = manifest.version.trim().to_string();
    if version.is_empty() {
        return Err("latest.json is missing a version".into());
    }
    let notes = manifest
        .notes
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let pub_date = manifest
        .pub_date
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    Ok(ReleaseNotes {
        version,
        notes,
        pub_date,
    })
}

fn validate_endpoint(endpoint: &str) -> Result<(), String> {
    let parsed =
        url::Url::parse(endpoint).map_err(|_| "invalid update endpoint URL".to_string())?;
    if parsed.scheme() == "https" {
        return Ok(());
    }
    #[cfg(test)]
    if parsed.scheme() == "http"
        && matches!(
            parsed.host(),
            Some(url::Host::Ipv4(ip)) if ip.is_loopback()
        )
    {
        return Ok(());
    }
    Err("update endpoint must use https://".into())
}

async fn fetch_release_notes(endpoint: &str) -> Result<ReleaseNotes, String> {
    validate_endpoint(endpoint)?;
    let mut resp = http_client()
        .get(endpoint)
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|e| e.without_url().to_string())?;
    if !resp.status().is_success() {
        return Err(format!(
            "update server returned HTTP {}",
            resp.status().as_u16()
        ));
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| e.without_url().to_string())?
    {
        if buf.len().saturating_add(chunk.len()) > MAX_MANIFEST_BYTES {
            return Err("latest.json response exceeded size limit".into());
        }
        buf.extend_from_slice(&chunk);
    }
    parse_manifest(&buf)
}

/// Fetches the latest release's version and release notes from the configured
/// updater `latest.json` endpoint. Returns `None` on builds without an updater.
#[tauri::command]
pub async fn latest_release_notes(app: tauri::AppHandle) -> Result<Option<ReleaseNotes>, String> {
    let Some(endpoint) = updater_endpoint(&app) else {
        return Ok(None);
    };
    fetch_release_notes(&endpoint).await.map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn parses_manifest_with_and_without_notes() {
        let full = br####"{
            "version": "0.2.0",
            "notes": "### Added\n- Release notes in About\n",
            "pub_date": "2026-12-20T18:00:00Z",
            "platforms": {}
        }"####;
        let parsed = parse_manifest(full).unwrap();
        assert_eq!(parsed.version, "0.2.0");
        assert_eq!(parsed.notes, "### Added\n- Release notes in About");
        assert_eq!(parsed.pub_date.as_deref(), Some("2026-12-20T18:00:00Z"));

        let minimal = br#"{"version":"0.2.0"}"#;
        let parsed = parse_manifest(minimal).unwrap();
        assert_eq!(parsed.version, "0.2.0");
        assert_eq!(parsed.notes, "");
        assert_eq!(parsed.pub_date, None);
    }

    #[test]
    fn rejects_non_https_remote_endpoint() {
        assert!(validate_endpoint("http://example.com/latest.json").is_err());
        assert!(validate_endpoint("https://example.com/latest.json").is_ok());
    }

    #[tokio::test]
    async fn fetches_release_notes_from_mock_server() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let body = r#"{"version":"0.2.0","notes":"- Fixed things\n- Hardened SSH","pub_date":"2026-12-20T12:00:00Z"}"#;
        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut req = [0u8; 1024];
            let _ = sock.read(&mut req).await;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            sock.write_all(resp.as_bytes()).await.unwrap();
        });

        let notes = fetch_release_notes(&format!("http://{addr}/latest.json"))
            .await
            .unwrap();
        server.await.unwrap();
        assert_eq!(notes.version, "0.2.0");
        assert_eq!(notes.notes, "- Fixed things\n- Hardened SSH");
        assert_eq!(notes.pub_date.as_deref(), Some("2026-12-20T12:00:00Z"));
    }
}
