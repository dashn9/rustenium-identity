use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use base64::Engine;
use tracing::{debug, info, warn};

// ---------------------------------------------------------------------------
// Config
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct ProxyConfig {
    bind_addr: SocketAddr,
    upstream_proxy: Option<String>,
    upstream_username: Option<String>,
    upstream_password: Option<String>,
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            bind_addr: "127.0.0.1:0".parse().unwrap(),
            upstream_proxy: None,
            upstream_username: None,
            upstream_password: None,
        }
    }
}

impl ProxyConfig {
    fn from_proxy_url(url: &str) -> Result<Self, String> {
        let rest = url
            .strip_prefix("https://")
            .or_else(|| url.strip_prefix("http://"))
            .ok_or_else(|| format!("Unsupported or missing scheme in proxy URL: {url}"))?;

        let (creds, hostport) = if let Some(at) = rest.rfind('@') {
            (Some(&rest[..at]), &rest[at + 1..])
        } else {
            (None, rest)
        };

        let (username, password) = match creds {
            Some(c) => {
                if let Some((u, p)) = c.split_once(':') {
                    (Some(u.to_string()), Some(p.to_string()))
                } else {
                    (Some(c.to_string()), None)
                }
            }
            None => (None, None),
        };

        if hostport.is_empty() {
            return Err("Missing host in proxy URL".into());
        }

        Ok(Self {
            bind_addr: "127.0.0.1:0".parse().unwrap(),
            upstream_proxy: Some(hostport.to_string()),
            upstream_username: username,
            upstream_password: password,
        })
    }

}

// ---------------------------------------------------------------------------
// Server
// ---------------------------------------------------------------------------

struct ProxyServer {
    config: Arc<ProxyConfig>,
}

impl ProxyServer {
    fn new(config: ProxyConfig) -> Self {
        Self { config: Arc::new(config) }
    }

    async fn start_background(self) -> io::Result<SocketAddr> {
        let listener = TcpListener::bind(self.config.bind_addr).await?;
        let addr = listener.local_addr()?;
        tokio::spawn(async move { self.run(listener).await });
        Ok(addr)
    }

    async fn run(&self, listener: TcpListener) {
        loop {
            let (stream, client_addr) = match listener.accept().await {
                Ok(accepted) => accepted,
                Err(e) => {
                    warn!("proxy could not accept a connection: {e}");
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    continue;
                }
            };
            let config = self.config.clone();
            tokio::spawn(async move {
                let io = TokioIo::new(stream);
                let service = service_fn(move |req| {
                    let config = config.clone();
                    async move { handle_request(req, config, client_addr).await }
                });
                if let Err(e) = http1::Builder::new()
                    .preserve_header_case(true)
                    .title_case_headers(true)
                    .serve_connection(io, service)
                    .with_upgrades()
                    .await
                {
                    warn!("[{}] Chrome's connection to the proxy failed: {}", client_addr, e);
                }
            });
        }
    }
}

// ---------------------------------------------------------------------------
// Request handler
// ---------------------------------------------------------------------------

async fn handle_request(
    req: Request<Incoming>,
    config: Arc<ProxyConfig>,
    client_addr: SocketAddr,
) -> Result<Response<String>, hyper::Error> {
    let method = req.method().clone();
    let uri = req.uri().clone();
    debug!("[{}] {} {}", client_addr, method, uri);

    if method != Method::CONNECT {
        return Ok(Response::builder()
            .status(StatusCode::METHOD_NOT_ALLOWED)
            .body("Only CONNECT is supported".into())
            .unwrap());
    }

    let destination = uri
        .authority()
        .map(|a| a.as_str().to_string())
        .unwrap_or_default();

    if destination.is_empty() {
        return Ok(Response::builder()
            .status(StatusCode::BAD_REQUEST)
            .body("Missing CONNECT destination".into())
            .unwrap());
    }

    debug!("[{}] CONNECT → {}", client_addr, destination);

    // Reach the destination before answering, so a failure reaches Chrome as a proxy error.
    let mut upstream = match connect_upstream(&destination, &config).await {
        Ok(upstream) => upstream,
        Err(e) => {
            warn!("proxy could not reach {destination}: {e}");
            return Ok(Response::builder()
                .status(StatusCode::BAD_GATEWAY)
                .body(String::new())
                .unwrap());
        }
    };

    tokio::spawn(async move {
        match hyper::upgrade::on(req).await {
            Ok(upgraded) => {
                let mut client = TokioIo::new(upgraded);
                match tokio::io::copy_bidirectional(&mut client, &mut upstream).await {
                    Ok((up, down)) => debug!("Tunnel closed {}: ↑{}B ↓{}B", destination, up, down),
                    Err(e) => warn!("[{}] tunnel to {} broke: {}", client_addr, destination, e),
                }
            }
            Err(e) => warn!("[{}] tunnel to {} could not start: {}", client_addr, destination, e),
        }
    });

    Ok(Response::builder()
        .status(StatusCode::OK)
        .body(String::new())
        .unwrap())
}

// ---------------------------------------------------------------------------
// Tunnel
// ---------------------------------------------------------------------------

/// A stream to `destination`, through the upstream proxy when one is set; gives up after 15 s.
async fn connect_upstream(destination: &str, config: &ProxyConfig) -> io::Result<TcpStream> {
    let connect = async {
        match &config.upstream_proxy {
            Some(proxy_addr) => {
                connect_via_upstream(
                    proxy_addr,
                    destination,
                    config.upstream_username.as_deref(),
                    config.upstream_password.as_deref(),
                )
                .await
            }
            None => TcpStream::connect(destination).await,
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(15), connect)
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "timed out after 15 s"))?
}

async fn connect_via_upstream(
    proxy_addr: &str,
    destination: &str,
    username: Option<&str>,
    password: Option<&str>,
) -> io::Result<TcpStream> {
    let mut stream = TcpStream::connect(proxy_addr)
        .await
        .map_err(|e| io::Error::new(e.kind(), format!("could not connect to the proxy {proxy_addr}: {e}")))?;

    let auth_header = match (username, password) {
        (Some(u), Some(p)) => {
            let encoded = base64::engine::general_purpose::STANDARD
                .encode(format!("{u}:{p}"));
            format!("Proxy-Authorization: Basic {encoded}\r\n")
        }
        _ => String::new(),
    };

    let req = format!(
        "CONNECT {destination} HTTP/1.1\r\nHost: {destination}\r\n{auth_header}Connection: keep-alive\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).await?;

    // Read the whole reply header byte by byte; a byte left unread would corrupt the tunnel.
    let mut reply = Vec::new();
    let mut byte = [0u8; 1];
    while !reply.ends_with(b"\r\n\r\n") {
        if reply.len() > 8192 || stream.read(&mut byte).await? == 0 {
            return Err(io::Error::other("the proxy sent no complete CONNECT reply"));
        }
        reply.push(byte[0]);
    }
    let reply = String::from_utf8_lossy(&reply);
    let status = reply.lines().next().unwrap_or_default();
    if !status.split_whitespace().nth(1).is_some_and(|code| code.starts_with('2')) {
        return Err(io::Error::new(
            io::ErrorKind::ConnectionRefused,
            format!("the proxy refused CONNECT: {status}"),
        ));
    }

    Ok(stream)
}

// ---------------------------------------------------------------------------
// Convenience
// ---------------------------------------------------------------------------

/// Start a local overlay proxy in the background from a full proxy URL
/// (e.g. `http://user:pass@host:port`). Returns the local `SocketAddr`
/// Chrome should be pointed at.
pub async fn start_overlay(proxy_url: &str) -> Result<SocketAddr, Box<dyn std::error::Error>> {
    let config = ProxyConfig::from_proxy_url(proxy_url)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    let addr = ProxyServer::new(config).start_background().await?;
    info!("proxy in use: {proxy_url} (Chrome connects through {addr})");
    Ok(addr)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_http_url_with_creds() {
        let c = ProxyConfig::from_proxy_url("http://alice:secret@proxy.example.com:8080").unwrap();
        assert_eq!(c.upstream_proxy.unwrap(), "proxy.example.com:8080");
        assert_eq!(c.upstream_username.unwrap(), "alice");
        assert_eq!(c.upstream_password.unwrap(), "secret");
    }

    #[test]
    fn parse_https_url_no_creds() {
        let c = ProxyConfig::from_proxy_url("https://10.0.0.1:3128").unwrap();
        assert_eq!(c.upstream_proxy.unwrap(), "10.0.0.1:3128");
        assert!(c.upstream_username.is_none());
    }

    #[test]
    fn parse_invalid_scheme() {
        assert!(ProxyConfig::from_proxy_url("socks5://host:1080").is_err());
    }

    #[test]
    fn default_config() {
        let c = ProxyConfig::default();
        assert_eq!(c.bind_addr.to_string(), "127.0.0.1:0");
        assert!(c.upstream_proxy.is_none());
    }
}
