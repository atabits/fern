//! TickTick Open API transport: OAuth (loopback redirect), token refresh, and project fetching.
//!
//! The mapping to Fern's import types lives in `fern_core::ticktick`; this module only speaks
//! HTTP. It is called from `cx.background_spawn`, so everything here is blocking.

use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail};
use base64::Engine as _;
use fern_core::ticktick::{Project, ProjectBundle, ProjectData, TickTickCredentials};
use serde::Deserialize;
use serde::de::DeserializeOwned;

/// TickTick requires the redirect URI registered on the developer app to match exactly.
pub const REDIRECT_PORT: u16 = 8080;
pub const REDIRECT_PATH: &str = "/callback";
pub const SCOPE: &str = "tasks:read";

const AUTH_URL: &str = "https://ticktick.com/oauth/authorize";
const TOKEN_URL: &str = "https://ticktick.com/oauth/token";
const API_BASE: &str = "https://api.ticktick.com/open/v1";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

pub struct TickTickClient {
    agent: ureq::Agent,
    auth_url: String,
    token_url: String,
    api_base: String,
}

impl Default for TickTickClient {
    fn default() -> Self {
        Self::new()
    }
}

impl TickTickClient {
    pub fn new() -> Self {
        Self::with_endpoints(API_BASE, TOKEN_URL, AUTH_URL)
    }

    /// Endpoint overrides for tests; production uses [`Self::new`].
    pub fn with_endpoints(
        api_base: impl Into<String>,
        token_url: impl Into<String>,
        auth_url: impl Into<String>,
    ) -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(REQUEST_TIMEOUT))
            .build()
            .into();
        Self {
            agent,
            auth_url: auth_url.into(),
            token_url: token_url.into(),
            api_base: api_base.into(),
        }
    }

    pub fn authorize_url(&self, client_id: &str, redirect_uri: &str, state: &str) -> String {
        format!(
            "{}?client_id={}&redirect_uri={}&response_type=code&scope={}&state={}",
            self.auth_url,
            encode(client_id),
            encode(redirect_uri),
            encode(SCOPE),
            encode(state),
        )
    }

    pub fn exchange_code(
        &self,
        client_id: &str,
        client_secret: &str,
        code: &str,
        redirect_uri: &str,
    ) -> Result<TokenSet> {
        let form = [
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("scope", SCOPE),
        ];
        self.token_request(client_id, client_secret, &form)
    }

    pub fn refresh(&self, credentials: &TickTickCredentials) -> Result<TokenSet> {
        let form = [
            ("grant_type", "refresh_token"),
            ("refresh_token", credentials.refresh_token.as_str()),
            ("scope", SCOPE),
        ];
        self.token_request(&credentials.client_id, &credentials.client_secret, &form)
    }

    fn token_request(
        &self,
        client_id: &str,
        client_secret: &str,
        form: &[(&str, &str)],
    ) -> Result<TokenSet> {
        let basic = base64::engine::general_purpose::STANDARD
            .encode(format!("{client_id}:{client_secret}"));
        let authorization = format!("Basic {basic}");
        let mut response = self
            .agent
            .post(&self.token_url)
            .header("Authorization", authorization)
            .header("Accept", "application/json")
            .send_form(form.iter().copied())
            .context("TickTick token request failed")?;
        let text = response
            .body_mut()
            .read_to_string()
            .context("invalid TickTick token response")?;
        let token: TokenResponse =
            serde_json::from_str(&text).context("invalid TickTick token response")?;
        Ok(TokenSet {
            access_token: token.access_token,
            refresh_token: token.refresh_token,
            expires_in: token.expires_in.unwrap_or(3600),
        })
    }

    /// Refreshes `credentials` in place when its access token is missing or about to expire.
    pub fn ensure_access_token(&self, credentials: &mut TickTickCredentials) -> Result<()> {
        let now = chrono::Utc::now().timestamp();
        if !credentials.access_token.is_empty() && credentials.expires_at - 60 > now {
            return Ok(());
        }
        let tokens = self.refresh(credentials)?;
        apply_tokens(credentials, tokens);
        Ok(())
    }

    /// Fetches every project and the Inbox, with their tasks and sections.
    pub fn fetch_all(&self, access_token: &str) -> Result<Vec<ProjectBundle>> {
        let projects: Vec<Project> = self
            .get_json(access_token, "/project")
            .context("cannot list TickTick projects")?;
        let mut bundles = Vec::with_capacity(projects.len() + 1);
        for project in projects {
            let path = format!("/project/{}/data", encode(&project.id));
            match self.get_json::<ProjectData>(access_token, &path) {
                Ok(data) => bundles.push(ProjectBundle {
                    project,
                    tasks: data.tasks.unwrap_or_default(),
                    columns: data.columns.unwrap_or_default(),
                }),
                Err(err) => eprintln!("fern: skipping TickTick project {}: {err:#}", project.id),
            }
        }
        // The Inbox is not part of /project; it is reachable by this fixed id.
        if let Ok(data) = self.get_json::<ProjectData>(access_token, "/project/inbox/data") {
            let mut inbox = ProjectBundle::inbox();
            inbox.tasks = data.tasks.unwrap_or_default();
            bundles.push(inbox);
        }
        Ok(bundles)
    }

    fn get_json<T: DeserializeOwned>(&self, access_token: &str, path: &str) -> Result<T> {
        let url = format!("{}{path}", self.api_base.trim_end_matches('/'));
        let mut response = self
            .agent
            .get(&url)
            .header("Authorization", format!("Bearer {access_token}"))
            .header("Accept", "application/json")
            .call()
            .with_context(|| format!("GET {url} failed"))?;
        let text = response
            .body_mut()
            .read_to_string()
            .context("cannot read TickTick response")?;
        serde_json::from_str(&text).with_context(|| format!("invalid TickTick response from {url}"))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenSet {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_in: i64,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<i64>,
}

/// Writes a token response into the stored credentials.
pub fn apply_tokens(credentials: &mut TickTickCredentials, tokens: TokenSet) {
    credentials.access_token = tokens.access_token;
    if let Some(refresh) = tokens.refresh_token {
        credentials.refresh_token = refresh;
    }
    credentials.expires_at = chrono::Utc::now().timestamp() + tokens.expires_in;
}

/// A one-shot loopback listener for the OAuth redirect. Binds only to localhost.
pub struct AuthListener {
    listeners: Vec<TcpListener>,
    state: String,
    redirect_uri: String,
    authorize_url: String,
    port: u16,
}

impl AuthListener {
    /// Starts listening on `port` (0 picks a free one) and builds the authorize URL.
    pub fn start(port: u16, client_id: &str, client: &TickTickClient) -> Result<Self> {
        let v4 = TcpListener::bind(("127.0.0.1", port)).with_context(|| {
            format!("cannot listen on 127.0.0.1:{port} for the TickTick callback")
        })?;
        let port = v4.local_addr().context("callback address")?.port();
        let mut listeners = vec![v4];
        // Browsers may resolve "localhost" to ::1 first; take it too when available.
        if let Ok(v6) = TcpListener::bind(("::1", port)) {
            listeners.push(v6);
        }
        let state = random_state()?;
        let redirect_uri = format!("http://localhost:{port}{REDIRECT_PATH}");
        let authorize_url = client.authorize_url(client_id, &redirect_uri, &state);
        Ok(Self {
            listeners,
            state,
            redirect_uri,
            authorize_url,
            port,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    pub fn authorize_url(&self) -> &str {
        &self.authorize_url
    }

    /// Waits for the browser callback and returns the authorization code.
    pub fn wait(self, timeout: Duration) -> Result<String> {
        for listener in &self.listeners {
            listener
                .set_nonblocking(true)
                .context("cannot poll the callback listener")?;
        }
        let deadline = Instant::now() + timeout;
        loop {
            for listener in &self.listeners {
                match listener.accept() {
                    Ok((stream, _)) => {
                        if let Some(result) = self.handle(stream) {
                            return result;
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(err) => return Err(err).context("callback listener failed"),
                }
            }
            if Instant::now() >= deadline {
                bail!("timed out waiting for TickTick authorization");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn handle(&self, mut stream: TcpStream) -> Option<Result<String>> {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let mut buffer = [0u8; 8192];
        let read = stream.read(&mut buffer).unwrap_or(0);
        let request = String::from_utf8_lossy(&buffer[..read]);
        let target = request
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .unwrap_or("");
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        if path != REDIRECT_PATH {
            let _ = respond(&mut stream, 404, "Not found.");
            return None;
        }
        let state = query_value(query, "state");
        if state.as_deref() != Some(self.state.as_str()) {
            let _ = respond(
                &mut stream,
                400,
                "This authorization response does not belong to Fern.",
            );
            return None;
        }
        if let Some(error) = query_value(query, "error") {
            let _ = respond(&mut stream, 400, "TickTick authorization was denied.");
            return Some(Err(anyhow::anyhow!(
                "TickTick authorization failed: {error}"
            )));
        }
        match query_value(query, "code").filter(|code| !code.is_empty()) {
            Some(code) => {
                let _ = respond(
                    &mut stream,
                    200,
                    "Fern is connected to TickTick. You can close this tab and return to the app.",
                );
                Some(Ok(code))
            }
            None => {
                let _ = respond(&mut stream, 400, "Missing authorization code.");
                None
            }
        }
    }
}

fn respond(stream: &mut TcpStream, status: u16, message: &str) -> std::io::Result<()> {
    let body = format!("<!doctype html><html><body><p>{message}</p></body></html>");
    let response = format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        if status == 200 { "OK" } else { "Error" },
        body.len(),
    );
    stream.write_all(response.as_bytes())?;
    stream.flush()
}

fn query_value(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        (decode(name) == key).then(|| decode(value))
    })
}

fn random_state() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes)
        .map_err(|err| anyhow::anyhow!("cannot generate the OAuth state: {err}"))?;
    Ok(hex::encode(bytes))
}

fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(byte) => {
                        out.push(byte);
                        i += 3;
                    }
                    Err(_) => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use std::net::TcpStream;

    use super::*;

    #[test]
    fn authorize_url_encodes_the_parameters() {
        let client = TickTickClient::new();
        let url =
            client.authorize_url("client id", "http://localhost:8080/callback", "state-value");
        assert!(url.contains("client_id=client%20id"));
        assert!(url.contains("redirect_uri=http%3A%2F%2Flocalhost%3A8080%2Fcallback"));
        assert!(url.contains("scope=tasks%3Aread"));
        assert!(url.contains("state=state-value"));
        assert!(url.contains("response_type=code"));
    }

    #[test]
    fn loopback_accepts_only_the_matching_state() {
        let client = TickTickClient::new();
        let listener = AuthListener::start(0, "client", &client).expect("listener");
        let port = listener.port();
        let state = listener
            .authorize_url()
            .split("state=")
            .nth(1)
            .expect("state in url")
            .to_owned();

        let trigger = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            // A wrong state is rejected and the listener keeps waiting.
            let mut wrong = TcpStream::connect(("127.0.0.1", port)).expect("connect");
            let _ = wrong.write_all(
                b"GET /callback?code=bad&state=nope HTTP/1.1\r\nHost: localhost\r\n\r\n",
            );
            let _ = wrong.read(&mut [0u8; 256]);
            let mut right = TcpStream::connect(("127.0.0.1", port)).expect("connect");
            let request = format!(
                "GET /callback?code=good&state={state} HTTP/1.1\r\nHost: localhost\r\n\r\n"
            );
            let _ = right.write_all(request.as_bytes());
            let _ = right.read(&mut [0u8; 512]);
        });

        let code = listener.wait(Duration::from_secs(3)).expect("callback");
        assert_eq!(code, "good");
        trigger.join().expect("trigger thread");
    }

    #[test]
    fn fetches_projects_and_tolerates_a_missing_inbox() {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let port = server.server_addr().to_ip().unwrap().port();
        let handle = std::thread::spawn(move || {
            for request in server.incoming_requests().take(3) {
                let body = if request.url() == "/project" {
                    r#"[{"id":"p1","name":"Work","sortOrder":1}]"#
                } else if request.url() == "/project/p1/data" {
                    r#"{"project":{"id":"p1","name":"Work"},"tasks":[{"id":"t1","title":"Hi"}],"columns":[]}"#
                } else {
                    request
                        .respond(tiny_http::Response::from_string("").with_status_code(404))
                        .unwrap();
                    continue;
                };
                request
                    .respond(tiny_http::Response::from_string(body))
                    .unwrap();
            }
        });
        let client = TickTickClient::with_endpoints(
            format!("http://127.0.0.1:{port}"),
            format!("http://127.0.0.1:{port}/token"),
            format!("http://127.0.0.1:{port}/authorize"),
        );
        let bundles = client.fetch_all("token").expect("fetch");
        // The Inbox request fails (the server is gone), which is not an error.
        assert_eq!(bundles.len(), 1);
        assert_eq!(bundles[0].project.name, "Work");
        assert_eq!(bundles[0].tasks[0].title.as_deref(), Some("Hi"));
        handle.join().unwrap();
    }

    #[test]
    fn exchanges_and_refreshes_tokens() {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let port = server.server_addr().to_ip().unwrap().port();
        let handle = std::thread::spawn(move || {
            for request in server.incoming_requests().take(2) {
                let body =
                    r#"{"access_token":"access","refresh_token":"refresh","expires_in":3600}"#;
                let response = tiny_http::Response::from_string(body).with_header(
                    tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..])
                        .unwrap(),
                );
                request.respond(response).unwrap();
            }
        });
        let client = TickTickClient::with_endpoints(
            "http://unused",
            format!("http://127.0.0.1:{port}/token"),
            "http://unused/authorize",
        );
        let tokens = client
            .exchange_code("id", "secret", "code", "http://localhost/callback")
            .expect("exchange");
        assert_eq!(tokens.access_token, "access");
        assert_eq!(tokens.refresh_token.as_deref(), Some("refresh"));

        let mut credentials = TickTickCredentials {
            client_id: "id".into(),
            client_secret: "secret".into(),
            access_token: String::new(),
            refresh_token: "refresh".into(),
            expires_at: 0,
        };
        client
            .ensure_access_token(&mut credentials)
            .expect("refresh");
        assert_eq!(credentials.access_token, "access");
        assert!(credentials.expires_at > chrono::Utc::now().timestamp());
        handle.join().unwrap();
    }
}
