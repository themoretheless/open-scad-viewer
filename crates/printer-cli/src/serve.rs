use crate::artifact::PrintArtifactBytes;
use crate::connect::{ConnectionArgs, ControlAction, VendorKind, control, discover, send_bytes};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use printer_core::{ArtifactKind, DiscoveryVendor, scrub_secrets};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::io::{Cursor, Read};
use std::net::SocketAddr;
use std::str::FromStr;
use std::time::Duration;
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

#[derive(Clone, Debug)]
pub struct ServeOptions {
    pub port: u16,
    pub discover_timeout: Duration,
    /// Browser origins allowed besides loopback (`http://localhost:*`, `http://127.0.0.1:*`).
    pub allowed_origins: Vec<String>,
}

/// 64 MiB artifact limit after base64 expansion plus JSON envelope headroom.
const MAX_REQUEST_BODY_BYTES: u64 = 96 * 1024 * 1024;

impl Default for ServeOptions {
    fn default() -> Self {
        Self {
            port: 17890,
            discover_timeout: Duration::from_secs(3),
            allowed_origins: Vec::new(),
        }
    }
}

#[derive(Deserialize)]
struct SendBody {
    vendor: String,
    config: ConfigBody,
    #[serde(rename = "fileName")]
    file_name: String,
    #[serde(rename = "bytesBase64")]
    bytes_base64: String,
}

#[derive(Deserialize)]
struct ControlBody {
    vendor: String,
    config: ConfigBody,
    action: String,
}

#[derive(Deserialize, Default)]
struct ConfigBody {
    #[serde(default)]
    host: String,
    #[serde(default)]
    access_code: Option<String>,
    #[serde(default)]
    serial: Option<String>,
    #[serde(default)]
    api_key: Option<String>,
    #[serde(default)]
    token: Option<String>,
    #[serde(default)]
    plate_gcode_path: Option<String>,
    #[serde(default)]
    verify_start: Option<bool>,
}

impl ConfigBody {
    fn into_args(self) -> ConnectionArgs {
        ConnectionArgs {
            host: self.host,
            access_code: self.access_code,
            serial: self.serial,
            api_key: self.api_key,
            token: self.token,
            plate_gcode_path: self
                .plate_gcode_path
                .unwrap_or_else(|| "Metadata/plate_1.gcode".into()),
            verify_start: self.verify_start.unwrap_or(true),
        }
    }
}

#[derive(Serialize)]
struct DiscoveredJson {
    vendor: String,
    display_name: Option<String>,
    host: String,
    port: Option<u16>,
    serial: Option<String>,
    model: Option<String>,
}

/// Bind `127.0.0.1` only and serve the Vue companion JSON API.
pub fn run_serve(opts: ServeOptions) -> Result<(), String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], opts.port));
    let server = Server::http(addr).map_err(|e| format!("bind {addr}: {e}"))?;
    eprintln!("printer-cli serve listening on http://{addr}");
    for mut request in server.incoming_requests() {
        let method = request.method().clone();
        let url = request.url().to_owned();
        let path = url.split('?').next().unwrap_or(&url);
        let origin = header_value(&request, "Origin");
        if let Some(origin) = origin.as_deref()
            && !origin_allowed(origin, &opts.allowed_origins)
        {
            respond(request, None, Err((403, "origin not allowed".into())));
            continue;
        }
        if !host_is_loopback(header_value(&request, "Host").as_deref()) {
            respond(request, None, Err((403, "host not allowed".into())));
            continue;
        }
        let result = match (method, path) {
            (Method::Get, "/health") => Ok(json!({ "ok": true })),
            (Method::Get, "/discover") => handle_discover(opts.discover_timeout),
            (Method::Post, "/send") => handle_send(&mut request),
            (Method::Post, "/control") => handle_control(&mut request),
            (Method::Options, _) => Ok(json!({ "ok": true })),
            _ => Err((404, "not found".into())),
        };
        respond(request, origin.as_deref(), result);
    }
    Ok(())
}

fn handle_discover(timeout: Duration) -> std::result::Result<serde_json::Value, (u16, String)> {
    let found = discover(
        timeout,
        &[DiscoveryVendor::Bambu, DiscoveryVendor::Snapmaker],
    )
    .map_err(|e| (502, e.message))?;
    let printers: Vec<_> = found
        .into_iter()
        .map(|p| DiscoveredJson {
            vendor: p.vendor,
            display_name: p.display_name,
            host: p.host,
            port: p.port,
            serial: p.serial,
            model: p.model,
        })
        .collect();
    Ok(json!({ "printers": printers }))
}

fn handle_send(request: &mut Request) -> std::result::Result<serde_json::Value, (u16, String)> {
    let body = read_json::<SendBody>(request)?;
    let vendor = VendorKind::from_str(&body.vendor).map_err(|e| (400, e))?;
    let args = body.config.into_args();
    let bytes = B64
        .decode(body.bytes_base64.as_bytes())
        .map_err(|e| (400, format!("invalid bytesBase64: {e}")))?;
    let kind = if body.file_name.to_ascii_lowercase().ends_with(".gcode.3mf")
        || body.file_name.to_ascii_lowercase().ends_with(".3mf")
    {
        ArtifactKind::Gcode3mf
    } else {
        ArtifactKind::Gcode
    };
    let art = PrintArtifactBytes {
        kind,
        bytes,
        file_name: body.file_name,
    };
    let outcome = send_bytes(vendor, &args, &art)
        .map_err(|e| (502, scrub_secrets(&e.message, &args.secrets())))?;
    Ok(json!({
        "remoteName": outcome.remote_name,
        "verified": outcome.verified,
        "gcodeState": outcome.gcode_state,
    }))
}

fn handle_control(request: &mut Request) -> std::result::Result<serde_json::Value, (u16, String)> {
    let body = read_json::<ControlBody>(request)?;
    let vendor = VendorKind::from_str(&body.vendor).map_err(|e| (400, e))?;
    let action = ControlAction::from_str(&body.action).map_err(|e| (400, e))?;
    let args = body.config.into_args();
    let status = control(vendor, &args, action)
        .map_err(|e| (502, scrub_secrets(&e.message, &args.secrets())))?;
    match status {
        Some(s) => Ok(json!({
            "state": format!("{:?}", s.state).to_ascii_lowercase(),
            "vendorState": s.vendor_state,
            "percent": s.percent,
            "layer": s.layer,
        })),
        None => Ok(json!({ "ok": true })),
    }
}

fn read_json<T: for<'de> Deserialize<'de>>(
    request: &mut Request,
) -> std::result::Result<T, (u16, String)> {
    if request
        .body_length()
        .is_some_and(|len| len as u64 > MAX_REQUEST_BODY_BYTES)
    {
        return Err((413, "request body too large".into()));
    }
    let mut buf = Vec::new();
    request
        .as_reader()
        .take(MAX_REQUEST_BODY_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|e| (400, format!("read body: {e}")))?;
    if buf.len() as u64 > MAX_REQUEST_BODY_BYTES {
        return Err((413, "request body too large".into()));
    }
    serde_json::from_slice(&buf).map_err(|e| (400, format!("invalid JSON: {e}")))
}

fn header_value(request: &Request, name: &'static str) -> Option<String> {
    request
        .headers()
        .iter()
        .find(|h| h.field.equiv(name))
        .map(|h| h.value.as_str().to_owned())
}

/// Loopback page origins (any port) plus explicitly configured ones. Any other
/// web page must not drive LAN printers through this companion.
fn origin_allowed(origin: &str, extra: &[String]) -> bool {
    if extra.iter().any(|allowed| allowed == origin) {
        return true;
    }
    ["http://localhost", "http://127.0.0.1", "http://[::1]"]
        .iter()
        .any(|base| {
            origin
                .strip_prefix(base)
                .is_some_and(|rest| rest.is_empty() || is_port_suffix(rest))
        })
}

/// Reject DNS-rebinding requests whose Host is not the loopback listener.
fn host_is_loopback(host: Option<&str>) -> bool {
    let Some(host) = host else { return true };
    ["localhost", "127.0.0.1", "[::1]"].iter().any(|name| {
        host.strip_prefix(name)
            .is_some_and(|rest| rest.is_empty() || is_port_suffix(rest))
    })
}

fn is_port_suffix(rest: &str) -> bool {
    rest.strip_prefix(':')
        .is_some_and(|port| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()))
}

fn respond(
    request: Request,
    origin: Option<&str>,
    result: std::result::Result<serde_json::Value, (u16, String)>,
) {
    let (status, body) = match result {
        Ok(value) => (200u16, value.to_string()),
        Err((code, message)) => (code, json!({ "error": message }).to_string()),
    };
    let mut headers =
        vec![Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap()];
    if let Some(origin) = origin.filter(|_| status != 403) {
        headers.push(Header::from_bytes("Access-Control-Allow-Origin", origin).unwrap());
        headers.push(Header::from_bytes("Vary", "Origin").unwrap());
        headers.push(Header::from_bytes("Access-Control-Allow-Headers", "Content-Type").unwrap());
        headers.push(
            Header::from_bytes("Access-Control-Allow-Methods", "GET, POST, OPTIONS").unwrap(),
        );
    }
    let response = Response::new(
        StatusCode(status),
        headers,
        Cursor::new(body.clone().into_bytes()),
        Some(body.len()),
        None,
    );
    let _ = request.respond(response);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_body_maps_defaults() {
        let args = ConfigBody {
            host: "192.168.1.1".into(),
            ..Default::default()
        }
        .into_args();
        assert_eq!(args.host, "192.168.1.1");
        assert!(args.verify_start);
        assert_eq!(args.plate_gcode_path, "Metadata/plate_1.gcode");
    }

    #[test]
    fn only_loopback_or_configured_origins_are_allowed() {
        let extra = vec!["https://viewer.example".to_owned()];
        for ok in ["http://localhost:5173", "http://127.0.0.1:4173", "http://[::1]:80", "http://localhost", "https://viewer.example"] {
            assert!(origin_allowed(ok, &extra), "{ok}");
        }
        for bad in ["https://evil.example", "http://localhost.evil.example", "http://127.0.0.1.evil.example:80", "http://localhost:", "null", "https://localhost:5173"] {
            assert!(!origin_allowed(bad, &extra), "{bad}");
        }
    }

    #[test]
    fn rebinding_hosts_are_refused() {
        assert!(host_is_loopback(Some("127.0.0.1:17890")));
        assert!(host_is_loopback(Some("localhost:17890")));
        assert!(!host_is_loopback(Some("attacker.example:17890")));
        assert!(!host_is_loopback(Some("localhost.attacker.example")));
    }
}
