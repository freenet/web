use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::{env, fs, path::PathBuf, sync::Arc};

use axum::{http::StatusCode, response::IntoResponse, routing::get, Router};
use axum_server::tls_rustls::RustlsConfig;
use clap::{value_parser, Arg, Command};
use dotenv::dotenv;
use ed25519_dalek::{SigningKey, VerifyingKey};
use log::{error, info, warn, LevelFilter};
use tokio::sync::Mutex;
use tower_http::trace::TraceLayer;

use crate::invite_pow::DEFAULT_POW_DIFFICULTY;
use crate::routes::InviteState;

mod ban_wave;
mod delegates;
mod errors;
mod handle_sign_cert;
mod invite;
mod invite_blocklist;
mod invite_pow;
mod payment_claim;
mod rate_limit;
mod routes;
mod tor;
mod vpn;

/// Canonical env var for the notary key directory. The legacy name
/// `DELEGATE_DIR` is also read (in `delegates::notary_dir`) for backward
/// compatibility with existing deployments. See freenet/web#24.
pub static NOTARY_DIR: &str = "NOTARY_DIR";

/// The token in an HTTP-01 challenge path, if it is a well-formed one. RFC 8555
/// section 8.3 limits tokens to the base64url alphabet.
fn challenge_token(path: &str) -> Option<&str> {
    let token = path.strip_prefix("/.well-known/acme-challenge/")?;
    let valid = !token.is_empty()
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    valid.then_some(token)
}

async fn serve_http01_challenge(
    challenge_dir: Arc<Mutex<Option<PathBuf>>>,
    uri: axum::http::Uri,
) -> impl IntoResponse {
    let Some(token) = challenge_token(uri.path()) else {
        return (StatusCode::NOT_FOUND, "Challenge not found".to_string());
    };
    let challenge_dir = challenge_dir.lock().await;

    if let Some(dir) = &*challenge_dir {
        let file_path = dir.join(token);
        if file_path.is_file() {
            match tokio::fs::read_to_string(&file_path).await {
                Ok(content) => (StatusCode::OK, content),
                Err(_) => (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to read challenge file".to_string(),
                ),
            }
        } else {
            warn!("Challenge file not found at path: {}", file_path.display());
            (StatusCode::NOT_FOUND, "Challenge not found".to_string())
        }
    } else {
        (
            StatusCode::NOT_FOUND,
            "Challenge directory not configured".to_string(),
        )
    }
}

async fn not_found() -> impl IntoResponse {
    (StatusCode::NOT_FOUND, "Sorry, this is not a valid path.")
}

async fn health() -> &'static str {
    "OK"
}

/// Load invite configuration from CLI arguments
/// Returns None if not all required configuration is present
fn load_invite_config(matches: &clap::ArgMatches) -> Option<InviteState> {
    let signing_key_path = matches.get_one::<String>("room-signing-key")?;
    let owner_vk_str = matches.get_one::<String>("room-owner-vk")?;
    let room_name = matches.get_one::<String>("room-name")?.clone();
    let rate_limit_file = PathBuf::from(
        matches
            .get_one::<String>("rate-limit-file")
            .map(|s| s.as_str())
            .unwrap_or("/var/lib/gkapi/invite_rate_limits.json"),
    );
    let tor_exit_cache = Some(PathBuf::from(
        matches
            .get_one::<String>("tor-exit-cache")
            .map(|s| s.as_str())
            .unwrap_or("/var/lib/gkapi/tor_exit_list.txt"),
    ));
    let global_invites_per_hour = matches.get_one::<usize>("global-invites-per-hour").copied();
    let invites_per_ip_per_day = matches
        .get_one::<u32>("invites-per-ip-per-day")
        .map(|n| *n as usize);
    let pow_base_difficulty = matches
        .get_one::<u8>("invite-pow-difficulty")
        .copied()
        .unwrap_or(DEFAULT_POW_DIFFICULTY);

    // Load signing key from file (32 bytes raw)
    let signing_key_bytes = match fs::read(signing_key_path) {
        Ok(bytes) => bytes,
        Err(e) => {
            error!(
                "Failed to read room signing key from {}: {}",
                signing_key_path, e
            );
            return None;
        }
    };

    if signing_key_bytes.len() != 32 {
        error!(
            "Room signing key must be exactly 32 bytes, got {}",
            signing_key_bytes.len()
        );
        return None;
    }

    let mut key_array = [0u8; 32];
    key_array.copy_from_slice(&signing_key_bytes);
    let inviter_signing_key = SigningKey::from_bytes(&key_array);

    // Parse owner verifying key from base58
    let owner_vk_bytes = match bs58::decode(owner_vk_str).into_vec() {
        Ok(bytes) => bytes,
        Err(e) => {
            error!(
                "Failed to decode room owner verifying key from base58: {}",
                e
            );
            return None;
        }
    };

    if owner_vk_bytes.len() != 32 {
        error!(
            "Room owner verifying key must be exactly 32 bytes, got {}",
            owner_vk_bytes.len()
        );
        return None;
    }

    let mut vk_array = [0u8; 32];
    vk_array.copy_from_slice(&owner_vk_bytes);
    let room_owner_vk = match VerifyingKey::from_bytes(&vk_array) {
        Ok(vk) => vk,
        Err(e) => {
            error!("Failed to parse room owner verifying key: {}", e);
            return None;
        }
    };

    Some(InviteState::new(
        rate_limit_file,
        tor_exit_cache,
        global_invites_per_hour,
        invites_per_ip_per_day,
        pow_base_difficulty,
        room_owner_vk,
        inviter_signing_key,
        room_name,
    ))
}

/// Install the process-wide rustls crypto provider.
///
/// REQUIRED, and load-bearing: this crate ends up with BOTH `rustls/aws-lc-rs`
/// (via axum-server's `tls-rustls`) and `rustls/ring` (via reqwest's
/// `rustls-tls`) enabled. When both provider features are on, rustls 0.23's
/// `CryptoProvider::from_crate_features()` returns `None` on purpose, and the
/// first TLS construction panics with:
///
///   no process-level CryptoProvider available -- call
///   CryptoProvider::install_default() before this point
///
/// That panic is on the main task, so gkapi dies at startup in HTTPS mode and
/// takes the donation and cert-signing endpoints down with it -- not just
/// invites. It is invisible to `cargo test`: nothing in the test suite builds
/// an `axum-server` `RustlsConfig`, and `cargo run` without `--tls-cert`
/// takes the plain-HTTP branch. Only an actual HTTPS start reaches it.
///
/// aws-lc-rs is chosen to preserve the provider axum-server used before
/// reqwest was introduced. Pinned by
/// `https_mode_starts_without_crypto_provider_panic` in tests/https_startup.rs.
fn install_crypto_provider() {
    if rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .is_err()
    {
        // Already installed (e.g. a second call in a test process). Not fatal:
        // the invariant we need is "a provider exists", not "we installed it".
        warn!("rustls crypto provider was already installed");
    }
}

#[tokio::main]
async fn main() {
    // MUST run before anything constructs a TLS config. See the function docs.
    install_crypto_provider();

    // Pre-scan argv for the legacy --delegate-dir spelling so we can emit a
    // deprecation warning before clap normalizes it to the canonical name.
    // (See the same pattern in rust/cli/src/bin/ghostkey.rs.)
    for arg in std::env::args().skip(1) {
        if arg == "--delegate-dir" || arg.starts_with("--delegate-dir=") {
            eprintln!(
                "warning: --delegate-dir is deprecated and will be removed in a future release. \
                 Use --notary-dir instead. See freenet/web#24."
            );
            break;
        }
    }

    // If the operator is running with only the legacy DELEGATE_DIR env var
    // set (e.g. via systemd unit or .env), hydrate NOTARY_DIR from it so
    // clap's .env("NOTARY_DIR") binding below can satisfy the required
    // flag without forcing an immediate migration. Warn loudly so the
    // signal is not buried.
    if env::var_os("NOTARY_DIR").is_none() {
        if let Some(legacy) = env::var_os("DELEGATE_DIR") {
            eprintln!(
                "warning: DELEGATE_DIR env var is deprecated and will be removed in a \
                 future release. Rename to NOTARY_DIR. See freenet/web#24."
            );
            env::set_var("NOTARY_DIR", legacy);
        }
    }

    let matches = Command::new("Freenet Certified Donation API")
        .arg(
            Arg::new("notary-dir")
                .long("notary-dir")
                .alias("delegate-dir")
                .env("NOTARY_DIR")
                .value_name("DIR")
                .help(
                    "Directory containing per-amount notary certificates and signing keys, \
                     optionally with a monthly schedule of YYYY-MM/ subdirectories \
                     (see rust/api/README.md). Falls back to the NOTARY_DIR env var and then to the legacy \
                     DELEGATE_DIR env var for backward compatibility.",
                )
                .required(true),
        )
        .arg(
            Arg::new("tls-cert")
                .long("tls-cert")
                .value_name("FILE")
                .help("Path to TLS certificate file"),
        )
        .arg(
            Arg::new("tls-key")
                .long("tls-key")
                .value_name("FILE")
                .help("Path to TLS private key file"),
        )
        .arg(
            Arg::new("port")
                .long("port")
                .value_name("PORT")
                .help("Sets the port to listen on")
                .value_parser(value_parser!(u16)),
        )
        .arg(
            Arg::new("challenge-dir")
                .long("challenge-dir")
                .value_name("DIR")
                .help("Directory for HTTP-01 challenge tokens"),
        )
        // River room invite configuration
        .arg(
            Arg::new("room-signing-key")
                .long("room-signing-key")
                .value_name("FILE")
                .env("ROOM_SIGNING_KEY_FILE")
                .help("Path to room member's signing key (32 bytes raw)"),
        )
        .arg(
            Arg::new("room-owner-vk")
                .long("room-owner-vk")
                .value_name("KEY")
                .env("ROOM_OWNER_VK")
                .help("Room owner's verifying key (base58 encoded)"),
        )
        .arg(
            Arg::new("room-name")
                .long("room-name")
                .value_name("NAME")
                .env("ROOM_NAME")
                .default_value("Freenet Chat")
                .help("Display name of the room"),
        )
        .arg(
            Arg::new("rate-limit-file")
                .long("rate-limit-file")
                .value_name("FILE")
                .env("RATE_LIMIT_FILE")
                .default_value("/var/lib/gkapi/invite_rate_limits.json")
                .help("Path to rate limit JSON file"),
        )
        .arg(
            Arg::new("tor-exit-cache")
                .long("tor-exit-cache")
                .value_name("FILE")
                .env("TOR_EXIT_CACHE")
                .default_value("/var/lib/gkapi/tor_exit_list.txt")
                .help("Path to the cached Tor exit-node list (refreshed hourly)"),
        )
        .arg(
            Arg::new("riverctl")
                .long("riverctl")
                .value_name("FILE")
                .env("RIVERCTL")
                .default_value("/usr/local/bin/riverctl")
                .help("riverctl binary used to read the room's bans"),
        )
        .arg(
            Arg::new("global-invites-per-hour")
                .long("global-invites-per-hour")
                .value_name("N")
                .env("GLOBAL_INVITES_PER_HOUR")
                .value_parser(value_parser!(usize))
                .help("Emergency hourly ceiling across all issued invitations (0 disables)."),
        )
        .arg(
            Arg::new("invites-per-ip-per-day")
                .long("invites-per-ip-per-day")
                .value_name("N")
                .env("INVITES_PER_IP_PER_DAY")
                .value_parser(value_parser!(u32).range(1..=100))
                .help("Invitations one IP may receive in 24 hours (default 4)."),
        )
        .arg(
            Arg::new("invite-pow-difficulty")
                .long("invite-pow-difficulty")
                .value_name("BITS")
                .env("INVITE_POW_DIFFICULTY")
                .value_parser(value_parser!(u8).range(1..=30))
                .default_value("16")
                .help("Base leading-zero-bit difficulty for invite proof of work"),
        )
        .get_matches();

    let notary_dir = matches.get_one::<String>("notary-dir").unwrap();
    let user_port = matches.get_one::<u16>("port");
    let challenge_dir = matches
        .get_one::<String>("challenge-dir")
        .map(PathBuf::from);
    // Canonical env var for downstream consumers (e.g. `delegates::notary_dir`).
    // The legacy `DELEGATE_DIR` hydration path above already fired before
    // clap parsed, so by this point NOTARY_DIR is either already set by
    // the operator or we set it from DELEGATE_DIR ourselves.
    env::set_var(NOTARY_DIR, notary_dir);

    env_logger::builder()
        .format_timestamp(Some(env_logger::TimestampPrecision::Millis))
        .format_module_path(false)
        .format_target(false)
        .filter_level(LevelFilter::Debug)
        .init();

    info!("Starting Freenet Certified Donation API");
    match dotenv() {
        Ok(path) => info!(".env file loaded successfully from: {:?}", path),
        Err(e) => error!("Failed to load .env file: {}", e),
    }

    env::var("NOTARY_DIR").expect("NOTARY_DIR environment variable not set");

    let challenge_dir = Arc::new(Mutex::new(challenge_dir));

    // Load invite configuration (optional)
    let invite_state = load_invite_config(&matches);

    let mut app = Router::new()
        .route("/health", get(health))
        .merge(routes::get_routes());

    // Add invite routes if configured
    if let Some(state) = invite_state {
        info!(
            "River room invite endpoint enabled for room: {}",
            state.room_name
        );
        // Keep the Tor exit list current. Invite issuance fails closed while
        // the list is unavailable so Tor blocking cannot silently degrade.
        tor::spawn_refresher(Arc::clone(&state.tor_exits));
        vpn::spawn_refresher(state.blocklist.vpns());
        invite_blocklist::spawn_ban_watcher(
            Arc::clone(&state.blocklist),
            Arc::clone(&state.ban_wave),
            PathBuf::from(matches.get_one::<String>("riverctl").unwrap()),
            state.room_owner_vk,
            state.inviter_signing_key.verifying_key(),
        );
        app = app.merge(routes::get_invite_routes(state));
    } else {
        warn!("River room invite endpoint not configured. Set ROOM_SIGNING_KEY_FILE and ROOM_OWNER_VK to enable.");
    }

    let app = app.layer(TraceLayer::new_for_http()).fallback(not_found);

    let challenge_dir_clone = challenge_dir.clone();
    let challenge_app =
        Router::new().fallback(move |uri| serve_http01_challenge(challenge_dir_clone.clone(), uri));

    let (is_https, default_port) = if matches.get_one::<String>("tls-cert").is_some()
        && matches.get_one::<String>("tls-key").is_some()
    {
        (true, 443)
    } else {
        (false, 8000)
    };

    let port = user_port.copied().unwrap_or(default_port);
    let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port);
    info!("Listening on {}", addr);

    let main_server = async {
        if is_https {
            info!("TLS certificate and key provided. Starting in HTTPS mode.");
            let tls_cert = matches.get_one::<String>("tls-cert").unwrap();
            let tls_key = matches.get_one::<String>("tls-key").unwrap();
            let tls_config =
                RustlsConfig::from_pem_file(PathBuf::from(tls_cert), PathBuf::from(tls_key))
                    .await
                    .unwrap();
            axum_server::bind_rustls(addr, tls_config)
                .serve(app.into_make_service_with_connect_info::<SocketAddr>())
                .await
                .unwrap();
        } else {
            info!("No TLS certificate and key provided. Starting in HTTP mode.");
            let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
            axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await
            .unwrap();
        }
    };

    if challenge_dir.lock().await.is_some() {
        let http_challenge_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 80);
        info!(
            "Starting HTTP-01 challenge server on {}",
            http_challenge_addr
        );
        let challenge_listener = tokio::net::TcpListener::bind(http_challenge_addr)
            .await
            .unwrap();
        let challenge_server = tokio::task::spawn(async move {
            axum::serve(challenge_listener, challenge_app)
                .await
                .unwrap();
        });

        tokio::select! {
            _ = main_server => {},
            _ = challenge_server => {},
        }
    } else {
        main_server.await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn get_challenge(dir: Option<PathBuf>, path: &str) -> (StatusCode, String) {
        let uri = path.parse().unwrap();
        let response = serve_http01_challenge(Arc::new(Mutex::new(dir)), uri)
            .await
            .into_response();
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn challenge_server_serves_a_token() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("Abc-123_xyz"), "token.thumbprint").unwrap();
        let dir = Some(root.path().to_path_buf());

        assert_eq!(
            get_challenge(dir, "/.well-known/acme-challenge/Abc-123_xyz").await,
            (StatusCode::OK, "token.thumbprint".to_string())
        );
        assert_eq!(
            get_challenge(None, "/.well-known/acme-challenge/Abc-123_xyz")
                .await
                .0,
            StatusCode::NOT_FOUND
        );
    }

    #[tokio::test]
    async fn challenge_server_only_serves_tokens() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("challenges");
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("token"), "inside").unwrap();
        fs::write(dir.join("sub/token"), "inside").unwrap();
        fs::write(dir.join("token.txt"), "inside").unwrap();
        let other = root.path().join("other");
        fs::write(&other, "outside").unwrap();

        let prefix = "/.well-known/acme-challenge/";
        for path in [
            format!("{prefix}{}", other.display()),
            format!("{prefix}../other"),
            format!("{prefix}sub/../../other"),
            format!("{prefix}sub/token"),
            format!("{prefix}token.txt"),
            format!("{prefix}sub"),
            format!("{prefix}missing"),
            prefix.to_string(),
            "/../other".to_string(),
            "/token".to_string(),
            "/".to_string(),
        ] {
            let (status, body) = get_challenge(Some(dir.clone()), &path).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
            assert!(
                !body.contains(root.path().to_str().unwrap()),
                "{path}: response names a local path: {body}"
            );
        }
    }
}
