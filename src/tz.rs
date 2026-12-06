use crate::error::IdentityError;

/// Timezone and country of the exit IP. Only the timezone is checked against the persona.
pub struct Geo {
    pub timezone: Option<String>,
    pub country_code: Option<String>,
}

/// Looks up the exit IP (the proxy's, or this host's/VPN's without one) and checks a set timezone against it.
pub async fn resolve_geo(explicit_tz: Option<&str>, proxy: Option<&str>) -> Geo {
    let explicit = explicit_tz.map(str::to_string);
    let proxy = proxy.filter(|p| !p.is_empty());
    let exit = fetch_from_ipapi(proxy).await;
    if let (Some(_), Err(error)) = (proxy, &exit) {
        tracing::warn!(%error, "proxy check failed");
    }

    match (explicit, exit) {
        (Some(tz), Ok(exit)) => {
            if exit.timezone.as_deref() != Some(tz.as_str()) {
                tracing::warn!(
                    timezone = %tz,
                    exit_timezone = ?exit.timezone,
                    "timezone does not match the exit IP"
                );
            }
            Geo { timezone: Some(tz), country_code: exit.country_code }
        }
        (Some(tz), Err(error)) => {
            tracing::warn!(%error, "could not check the timezone against the exit IP");
            Geo { timezone: Some(tz), country_code: None }
        }
        (None, Ok(exit)) => exit,
        (None, Err(error)) => {
            tracing::warn!(%error, "timezone not spoofed: exit IP lookup failed");
            Geo { timezone: None, country_code: None }
        }
    }
}

/// Query ip-api.com for the IANA timezone and ISO country of the current IP
/// (optionally routed through a proxy).
async fn fetch_from_ipapi(proxy: Option<&str>) -> Result<Geo, IdentityError> {
    let mut builder = reqwest::Client::builder().timeout(std::time::Duration::from_secs(5));
    if let Some(proxy_url) = proxy {
        builder = builder.proxy(
            reqwest::Proxy::all(proxy_url)
                .map_err(|e| IdentityError::TimezoneError(format!("invalid proxy: {e}")))?,
        );
    }
    let client = builder
        .build()
        .map_err(|e| IdentityError::TimezoneError(format!("http client error: {e}")))?;

    let resp: serde_json::Value = client
        .get("http://ip-api.com/json/?fields=query,timezone,countryCode")
        .send()
        .await
        .map_err(|e| IdentityError::TimezoneError(format!("ip-api request failed: {e}")))?
        .json()
        .await
        .map_err(|e| IdentityError::TimezoneError(format!("ip-api parse failed: {e}")))?;

    let timezone = resp
        .get("timezone")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| IdentityError::TimezoneError("ip-api returned no timezone".into()))?;

    let country_code = resp.get("countryCode").and_then(|v| v.as_str()).map(|s| s.to_uppercase());
    if proxy.is_some() {
        let ip = resp.get("query").and_then(|v| v.as_str()).unwrap_or_default();
        let country = country_code.as_deref().unwrap_or("?");
        tracing::info!("proxy working: exit IP {ip} ({country}, {timezone})");
    }
    Ok(Geo { timezone: Some(timezone), country_code })
}