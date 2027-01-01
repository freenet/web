use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path as FsPath, PathBuf};
use std::str::FromStr;
use std::sync::Arc;

use axum::{
    extract::{ConnectInfo, Path, State},
    http::HeaderMap,
    http::{header::CONTENT_TYPE, HeaderValue, Method, StatusCode},
    response::{IntoResponse, Json},
    routing::{get, post},
    Router,
};
use ed25519_dalek::{SigningKey, VerifyingKey};
use ghostkey_lib::armorable::Armorable;
use log::{error, info, warn};
use serde::{Deserialize, Serialize};
use stripe::{Client, Currency, PaymentIntent, PaymentIntentId};

use crate::ban_wave::BanWave;
use crate::delegates::{current_notary, quoted_notary, NOTARY_PERIOD_METADATA_KEY};
use crate::handle_sign_cert::{
    sign_certificate, CertificateError, SignCertificateRequest, SignCertificateResponse,
};
use crate::invite;
use crate::invite_blocklist::InviteBlocklist;
use crate::invite_pow::{PowChallenge, PowChallengeResponse, PowError, PowManager};
use crate::payment_claim::is_payment_intent_id;
use crate::rate_limit::{
    AggregateBucket, RateLimiter, DEFAULT_GLOBAL_INVITES_PER_HOUR, GLOBAL_WINDOW_MINUTES,
    MAX_INVITES_PER_WINDOW,
};
use crate::tor::TorExitList;
use tower_http::cors::CorsLayer;

/// Shared application state for invite generation
#[derive(Clone)]
pub struct InviteState {
    pub rate_limiter: Arc<RateLimiter>,
    /// Emergency ceiling across all successful invitation issuance.
    pub global_bucket: Arc<AggregateBucket>,
    pub pow: Arc<PowManager>,
    /// Membership test for "is this IP a Tor exit". An empty list makes the
    /// invite endpoint fail closed until the first refresh succeeds.
    pub tor_exits: Arc<TorExitList>,
    /// Addresses refused because accounts they got invites for were banned.
    pub blocklist: Arc<InviteBlocklist>,
    /// Makes invites scarcer while new accounts are being banned.
    pub ban_wave: Arc<BanWave>,
    pub room_owner_vk: VerifyingKey,
    pub inviter_signing_key: SigningKey,
    pub room_name: String,
}

impl InviteState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        rate_limit_file: PathBuf,
        tor_exit_cache: Option<PathBuf>,
        global_invites_per_hour: Option<usize>,
        invites_per_ip_per_day: Option<usize>,
        pow_base_difficulty: u8,
        room_owner_vk: VerifyingKey,
        inviter_signing_key: SigningKey,
        room_name: String,
    ) -> Self {
        // The files of the blocklist and the ban wave live beside the rate-limit file.
        let state_dir = rate_limit_file.parent().unwrap_or(FsPath::new(""));
        let blocklist = Arc::new(InviteBlocklist::new(state_dir));
        let ban_wave = Arc::new(BanWave::new(state_dir));
        let rate_limiter = Arc::new(
            RateLimiter::new(rate_limit_file, 24)
                .with_max_per_window(invites_per_ip_per_day.unwrap_or(MAX_INVITES_PER_WINDOW)),
        );
        let invites_per_ip = rate_limiter.max_per_window();
        if invites_per_ip != MAX_INVITES_PER_WINDOW {
            warn!(
                "INVITES_PER_IP_PER_DAY is {invites_per_ip}, not the default of \
                 {MAX_INVITES_PER_WINDOW}. Remove it from the unit file if this is left over."
            );
        }
        // This wording is a contract: tests/invite_limit_env.rs and the verify
        // step in rust/api/README.md both match it. Change them together.
        info!("Per-IP invite limit: {invites_per_ip} per 24 hours");
        let tor_exits = Arc::new(TorExitList::new(tor_exit_cache));
        let recent_ages = match rate_limiter.recent_events(GLOBAL_WINDOW_MINUTES) {
            // Seed only traffic the new policy would have admitted. Otherwise
            // a pre-deploy Tor wave consumes legitimate global headroom even
            // though every equivalent request is blocked after the restart.
            // The filter matches IPv4 keys and exact-address legacy IPv6 keys
            // only: IPv6 keys recorded since prefix keying are /64 prefixes,
            // which do not normally equal a listed exit address.
            Ok(events) => events
                .into_iter()
                .filter_map(|(ip, age)| (!tor_exits.is_exit(&ip)).then_some(age))
                .collect(),
            Err(e) => {
                warn!("Could not seed global invite ceiling from persistent state: {e}");
                Vec::new()
            }
        };
        info!(
            "Seeding global invite ceiling with {} invitation(s) from the last hour",
            recent_ages.len()
        );
        Self {
            rate_limiter,
            global_bucket: Arc::new(
                AggregateBucket::new_seeded(
                    global_invites_per_hour.unwrap_or(DEFAULT_GLOBAL_INVITES_PER_HOUR),
                    GLOBAL_WINDOW_MINUTES,
                    recent_ages,
                )
                .with_ban_wave(Arc::clone(&ban_wave)),
            ),
            pow: Arc::new(PowManager::new(pow_base_difficulty)),
            tor_exits,
            blocklist,
            ban_wave,
            room_owner_vk,
            inviter_signing_key,
            room_name,
        }
    }
}

#[derive(Serialize)]
pub struct ErrorResponse {
    error: String,
    status: u16,
}

#[derive(Serialize, Deserialize)]
struct Message {
    content: String,
}

#[derive(Deserialize, Debug)]
pub struct DonationRequest {
    pub amount: i64,
}

/// HTTP response for donation create / update.
///
/// During the 0.2.0 rename transition the notary certificate is emitted in
/// BOTH `delegate_certificate_base64` (legacy) and `notary_certificate_base64`
/// (canonical) fields with identical values. See `SignCertificateResponse`
/// for the full rationale and freenet/web#24 for tracking.
#[derive(Serialize)]
pub struct DonationResponse {
    pub client_secret: String,
    pub payment_intent_id: String,
    pub delegate_certificate_base64: String,
    pub notary_certificate_base64: String,
}

async fn index() -> impl IntoResponse {
    Json(serde_json::json!({
        "message": "Hello, world!"
    }))
}

async fn get_message() -> impl IntoResponse {
    Json(Message {
        content: String::from("Welcome to the Freenet API! This message confirms that the API is functioning correctly."),
    })
}

async fn sign_certificate_route(
    Json(request): Json<SignCertificateRequest>,
) -> Result<Json<SignCertificateResponse>, (StatusCode, Json<ErrorResponse>)> {
    info!("Received sign-certificate request: {:?}", request);
    match sign_certificate(request).await {
        Ok(response) => {
            info!("Certificate signed successfully");
            Ok(Json(response))
        }
        Err(e) => {
            error!("Error signing certificate: {:?}", e);
            Err(certificate_error_response(e))
        }
    }
}

fn certificate_error_response(e: CertificateError) -> (StatusCode, Json<ErrorResponse>) {
    match e {
        CertificateError::PaymentNotSuccessful | CertificateError::PaymentMethodMissing => (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: "Payment not successful. Please check your payment details and try again."
                    .to_string(),
                status: StatusCode::BAD_REQUEST.as_u16(),
            }),
        ),
        CertificateError::NotaryMismatch => {
            // donation-success.js looks for "different notary
            // certificate" to tell this from CertificateAlreadySigned,
            // where it must not discard its key.
            (StatusCode::CONFLICT, Json(ErrorResponse {
                        error: "This page prepared your key against a different notary certificate than your payment was quoted. Reload the page to try again; your donation has not been used.".to_string(),
                        status: StatusCode::CONFLICT.as_u16(),
                    }))
        }
        CertificateError::InvalidPaymentIntentId => (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: "Invalid payment reference".to_string(),
                status: StatusCode::BAD_REQUEST.as_u16(),
            }),
        ),
        CertificateError::CertificateAlreadySigned => (
            StatusCode::CONFLICT,
            Json(ErrorResponse {
                error: "Certificate has already been signed for this payment.".to_string(),
                status: StatusCode::CONFLICT.as_u16(),
            }),
        ),
        CertificateError::KeyError(_) => {
            // The detail (server paths, metadata values) is logged
            // above; the client only needs to know it was ours.
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "The server could not load its signing key. Please try again later."
                        .to_string(),
                    status: StatusCode::INTERNAL_SERVER_ERROR.as_u16(),
                }),
            )
        }
        _ => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: "An unexpected error occurred. Please try again later.".to_string(),
                status: StatusCode::INTERNAL_SERVER_ERROR.as_u16(),
            }),
        ),
    }
}

#[derive(Debug)]
pub enum DonationError {
    /// The request's PaymentIntent id is not well-formed.
    InvalidPaymentIntentId,
    NotFound(&'static str),
    StripeError(stripe::StripeError),
    EnvError(std::env::VarError),
    OtherError(String),
}

impl IntoResponse for DonationError {
    fn into_response(self) -> axum::response::Response {
        let (status, error_message) = match self {
            DonationError::InvalidPaymentIntentId => {
                (StatusCode::BAD_REQUEST, "Invalid payment reference")
            }
            DonationError::NotFound(what) => (StatusCode::NOT_FOUND, what),
            DonationError::StripeError(e) => {
                error!("Stripe error: {:?}", e);
                (StatusCode::INTERNAL_SERVER_ERROR, "Stripe error occurred")
            }
            DonationError::EnvError(e) => {
                error!("Environment variable error: {:?}", e);
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Environment variable error",
                )
            }
            DonationError::OtherError(e) => {
                error!("Other error: {:?}", e);
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "An unexpected error occurred",
                )
            }
        };

        let body = Json(ErrorResponse {
            error: error_message.to_string(),
            status: status.as_u16(),
        });

        (status, body).into_response()
    }
}

async fn create_donation(
    Json(request): Json<DonationRequest>,
) -> Result<Json<DonationResponse>, DonationError> {
    info!("Received create-donation request: {:?}", request);

    let secret_key = std::env::var("STRIPE_SECRET_KEY").map_err(DonationError::EnvError)?;
    let client = Client::new(&secret_key);

    let currency = Currency::USD;

    let amount_dollars = request.amount / 100;

    // Quote the current notary and record which one on the PaymentIntent, so
    // /sign-certificate signs with the pair this certificate belongs to.
    let notary = current_notary(amount_dollars as u64).map_err(|e| {
        error!("Error getting notary: {:?}", e);
        DonationError::OtherError("Error getting notary".to_string())
    })?;

    let mut metadata = HashMap::new();
    metadata.insert("donation_type".to_string(), "freenet".to_string());
    if let Some(period) = &notary.period {
        metadata.insert(NOTARY_PERIOD_METADATA_KEY.to_string(), period.clone());
    }

    let params = stripe::CreatePaymentIntent {
        amount: request.amount,
        currency,
        automatic_payment_methods: None,
        metadata: Some(metadata),
        description: Some("Freenet Donation"),
        statement_descriptor: Some("Freenet Donation"),
        statement_descriptor_suffix: Some("Thank You"),
        payment_method_types: Some(vec!["card".to_string()]),
        capture_method: None,
        confirm: None,
        setup_future_usage: None,
        confirmation_method: None,
        customer: None,
        error_on_requires_action: None,
        mandate: None,
        mandate_data: None,
        off_session: None,
        on_behalf_of: None,
        payment_method: None,
        payment_method_data: None,
        payment_method_options: Some(stripe::CreatePaymentIntentPaymentMethodOptions {
            card: Some(stripe::CreatePaymentIntentPaymentMethodOptionsCard {
                request_three_d_secure: Some(stripe::CreatePaymentIntentPaymentMethodOptionsCardRequestThreeDSecure::Automatic),
                ..Default::default()
            }),
            ..Default::default()
        }),
        receipt_email: None,
        return_url: None,
        shipping: None,
        transfer_data: None,
        transfer_group: None,
        application_fee_amount: None,
        use_stripe_sdk: None,
        expand: &[],
        payment_method_configuration: None,
        radar_options: None,
    };

    let intent = PaymentIntent::create(&client, params)
        .await
        .map_err(DonationError::StripeError)?;

    info!("Payment intent created successfully");

    let cert_base64 = notary.certificate.to_base64().unwrap();

    match intent.client_secret {
        Some(secret) => Ok(Json(DonationResponse {
            client_secret: secret,
            payment_intent_id: intent.id.to_string(),
            delegate_certificate_base64: cert_base64.clone(),
            notary_certificate_base64: cert_base64,
        })),
        None => {
            error!("Client secret is missing from the PaymentIntent");
            Err(DonationError::OtherError(
                "Client secret is missing".to_string(),
            ))
        }
    }
}

#[derive(Deserialize, Debug)]
pub struct UpdateDonationRequest {
    pub payment_intent_id: String,
    pub amount: i64,
}

async fn update_donation(
    Json(request): Json<UpdateDonationRequest>,
) -> Result<Json<DonationResponse>, DonationError> {
    info!("Received update-donation request: {:?}", request);

    // Accept only well-formed PaymentIntent ids, before any Stripe call.
    if !is_payment_intent_id(&request.payment_intent_id) {
        return Err(DonationError::InvalidPaymentIntentId);
    }

    let secret_key = std::env::var("STRIPE_SECRET_KEY").map_err(DonationError::EnvError)?;
    let client = Client::new(&secret_key);

    let payment_intent_id = PaymentIntentId::from_str(&request.payment_intent_id)
        .map_err(|_| DonationError::InvalidPaymentIntentId)?;

    let amount_dollars = request.amount / 100;

    // The browser replaces its stored certificate with the one returned here,
    // so re-quote and re-record the period in the same update as the amount.
    // An empty value deletes the key, i.e. the flat files.
    let notary = current_notary(amount_dollars as u64).map_err(|e| {
        error!("Error getting notary: {:?}", e);
        DonationError::OtherError("Error getting notary".to_string())
    })?;
    let mut metadata = HashMap::new();
    metadata.insert(
        NOTARY_PERIOD_METADATA_KEY.to_string(),
        notary.period.clone().unwrap_or_default(),
    );

    let params = stripe::UpdatePaymentIntent {
        amount: Some(request.amount),
        metadata: Some(metadata),
        ..Default::default()
    };

    let updated_intent = stripe::PaymentIntent::update(&client, &payment_intent_id, params)
        .await
        .map_err(DonationError::StripeError)?;

    info!("Payment intent updated successfully");

    let cert_base64 = notary.certificate.to_base64().unwrap();

    Ok(Json(DonationResponse {
        client_secret: updated_intent.client_secret.unwrap_or_default(),
        payment_intent_id: updated_intent.id.to_string(),
        delegate_certificate_base64: cert_base64.clone(),
        notary_certificate_base64: cert_base64,
    }))
}

async fn check_payment_status_route(
    Path(payment_intent_id): Path<String>,
) -> Result<StatusCode, DonationError> {
    info!(
        "Received check-payment-status request for PaymentIntent ID: {}",
        payment_intent_id
    );

    // Accept only well-formed PaymentIntent ids, before any Stripe call.
    if !is_payment_intent_id(&payment_intent_id) {
        return Err(DonationError::InvalidPaymentIntentId);
    }

    let secret_key = std::env::var("STRIPE_SECRET_KEY").map_err(DonationError::EnvError)?;
    let client = Client::new(&secret_key);

    let payment_intent_id = PaymentIntentId::from_str(&payment_intent_id)
        .map_err(|_| DonationError::InvalidPaymentIntentId)?;

    let intent = stripe::PaymentIntent::retrieve(&client, &payment_intent_id, &[])
        .await
        .map_err(DonationError::StripeError)?;

    if intent.status == stripe::PaymentIntentStatus::Succeeded {
        info!("Payment intent succeeded");
        Ok(StatusCode::OK)
    } else {
        error!("Payment intent not successful: {:?}", intent.status);
        Err(DonationError::OtherError(
            "Payment not successful".to_string(),
        ))
    }
}

#[derive(Serialize)]
pub struct NotaryCertificateResponse {
    pub notary_certificate_base64: String,
}

/// The notary certificate a PaymentIntent was quoted, which is the one the
/// donor must blind against. The success page asks for it instead of trusting
/// localStorage, which every tab shares and which may hold a later quote, from
/// another checkout, for a different month's key.
async fn notary_certificate_route(
    Path(payment_intent_id): Path<String>,
) -> Result<Json<NotaryCertificateResponse>, DonationError> {
    // Accept only well-formed PaymentIntent ids, before any Stripe call. A
    // malformed or unknown id is the caller's problem, not a server error, and
    // this endpoint is unauthenticated: 404, not an error log.
    if !is_payment_intent_id(&payment_intent_id) {
        return Err(DonationError::NotFound("Payment not found"));
    }

    let secret_key = std::env::var("STRIPE_SECRET_KEY").map_err(DonationError::EnvError)?;
    let client = Client::new(&secret_key);
    let payment_intent_id = PaymentIntentId::from_str(&payment_intent_id)
        .map_err(|_| DonationError::NotFound("Payment not found"))?;
    // Only Stripe saying "no such PaymentIntent" is a 404; an outage or a bad
    // key stays a logged server error.
    let intent = match stripe::PaymentIntent::retrieve(&client, &payment_intent_id, &[]).await {
        Ok(intent) => intent,
        Err(stripe::StripeError::Stripe(e)) if e.http_status == 404 => {
            warn!("notary-certificate: no PaymentIntent {}", payment_intent_id);
            return Err(DonationError::NotFound("Payment not found"));
        }
        Err(e) => return Err(DonationError::StripeError(e)),
    };

    let notary = quoted_notary(
        (intent.amount / 100) as u64,
        intent
            .metadata
            .get(NOTARY_PERIOD_METADATA_KEY)
            .map(String::as_str),
    )
    .map_err(|e| {
        error!("Error getting quoted notary for {}: {:?}", intent.id, e);
        DonationError::OtherError("Error getting notary".to_string())
    })?;

    Ok(Json(NotaryCertificateResponse {
        notary_certificate_base64: notary.certificate.to_base64().unwrap(),
    }))
}

// ============================================================================
// River Room Invite Endpoint
// ============================================================================

#[derive(Serialize)]
pub struct CreateInviteResponse {
    pub invite_code: String,
    pub room_name: String,
}

#[derive(Serialize)]
pub struct InviteErrorResponse {
    pub error: String,
    pub retry_after_seconds: Option<i64>,
}

#[derive(Deserialize)]
struct CreateInviteRequest {
    #[serde(flatten)]
    challenge: PowChallenge,
    nonce: u64,
}

/// Extract the client IP used to key the invite rate limiter.
///
/// We deliberately key on the TCP connection's peer address (`addr.ip()`) and
/// trust `X-Forwarded-For` ONLY when the TCP peer is loopback, i.e. our own
/// caddy reverse proxy on the same host. For any other peer we key on
/// `addr.ip()`, because those headers are fully client-controlled and blanket
/// trust would let a spammer bypass the limit by rotating a spoofed header.
///
/// This became load-bearing on 2026-08-28 when gkapi moved from vega (where it
/// bound :80/:443 directly) to nova behind caddy. Every request then arrived
/// from 127.0.0.1, so ALL users collapsed into one rate-limit bucket and the
/// 5th invite in the window was refused for everyone. Do not re-add blanket
/// `X-Forwarded-For` trust, and do not remove the loopback guard.
fn get_client_ip(addr: SocketAddr, headers: &HeaderMap) -> IpAddr {
    // Only a loopback peer is our own reverse proxy. A direct internet client
    // can never present one, so header trust cannot be reached from outside.
    // `to_canonical()` first: a dual-stack listener presents a loopback peer as
    // the IPv4-mapped `::ffff:127.0.0.1`, for which `is_loopback()` is FALSE.
    // Without the unmapping this fails CLOSED into the very bug it fixes — the
    // header is ignored, every request keys on the proxy address, and all users
    // collapse into one rate-limit bucket. Today's socket is IPv4-only and caddy
    // targets 127.0.0.1 explicitly, so it does not bite; this keeps it from
    // biting if either ever changes.
    if !addr.ip().to_canonical().is_loopback() {
        return addr.ip();
    }
    // Caddy (2.11.4, bare `reverse_proxy`, no `trusted_proxies`) DISCARDS any
    // client-supplied X-Forwarded-For and sets a single entry: the true client
    // IP. Measured against the deployed config 2026-08-30, not assumed — an
    // earlier version of this comment said caddy APPENDS, which is what it did
    // before 2.7 and is no longer true with an empty `trusted_proxies`.
    //
    // We take the rightmost entry anyway, so this stays correct if caddy is
    // ever given `trusted_proxies` and starts appending again. Taking the
    // leftmost would restore the spoofing hole the doc comment above warns of.
    //
    // TRAP: if a CDN is ever placed in front of caddy AND added to
    // `trusted_proxies`, the rightmost entry becomes the CDN EDGE, not the
    // client — which collapses every user behind that edge into one rate-limit
    // bucket. That is precisely the 2026-08-28 outage this function exists to
    // prevent. Revisit this function before adding `trusted_proxies`.
    // `get_all(..).last()`, not `get(..)`: `get` returns the FIRST header line,
    // so with two separate X-Forwarded-For lines it would return the
    // client-supplied one. Caddy folds duplicates into a single header and
    // `Set`s it, so that is not reachable today — but reading the last line
    // removes the silent dependency on that behaviour surviving a caddy upgrade.
    let forwarded = headers
        .get_all("x-forwarded-for")
        .iter()
        .last()
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.rsplit(',').next())
        .map(str::trim)
        .and_then(|v| v.parse::<IpAddr>().ok());

    match forwarded {
        Some(ip) => ip,
        None => {
            // Fail closed, but NOT silently. Every request keying on the proxy
            // address is precisely the outage this function exists to prevent
            // (all clients collapse into one rate-limit bucket), and it
            // previously produced no log line at all. A loopback peer with no
            // usable X-Forwarded-For should be impossible in production, so if
            // this fires the deployment is misconfigured.
            warn!(
                "loopback peer {} sent no usable X-Forwarded-For; keying on the \
                 proxy address. If this repeats, the reverse proxy is not \
                 forwarding the client and per-IP rate limiting is degraded.",
                addr.ip()
            );
            addr.ip()
        }
    }
}

fn per_ip_limit_message(state: &InviteState) -> String {
    format!(
        "Rate limited. You can request up to {} invites per 24 hours.",
        state.rate_limiter.max_per_window()
    )
}

fn invite_error(
    status: StatusCode,
    message: impl Into<String>,
    retry_after_seconds: Option<i64>,
) -> (StatusCode, Json<InviteErrorResponse>) {
    (
        status,
        Json(InviteErrorResponse {
            error: message.into(),
            retry_after_seconds,
        }),
    )
}

/// Enforce the network-level admission policy before issuing a challenge or
/// accepting proof of work. Tor is intentionally blocked for this public room:
/// rotating exits defeated IP rate limiting during the July 2026 spam waves.
fn check_invite_network(
    state: &InviteState,
    client_ip: IpAddr,
) -> Result<(), (StatusCode, Json<InviteErrorResponse>)> {
    if state.tor_exits.is_empty() {
        error!(
            "Invite request from {} refused: Tor exit list is unavailable",
            client_ip
        );
        return Err(invite_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Invitations are temporarily unavailable. Please try again shortly.",
            Some(30),
        ));
    }
    if state.tor_exits.is_exit(&client_ip) {
        warn!("Invite request blocked from Tor exit: {}", client_ip);
        return Err(invite_error(
            StatusCode::FORBIDDEN,
            "Invitations are not available from this network.",
            None,
        ));
    }
    if let Some(entry) = state.blocklist.find(client_ip) {
        // The client is not told when a temporary entry ends: that would tell
        // whoever caused it when to come back.
        warn!("Invite request refused from blocked IP: {client_ip} (blocked by {entry})");
        return Err(invite_error(
            StatusCode::FORBIDDEN,
            "Invitations are not available from this network.",
            None,
        ));
    }
    Ok(())
}

async fn get_invite_challenge(
    State(state): State<InviteState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<Json<PowChallengeResponse>, (StatusCode, Json<InviteErrorResponse>)> {
    let client_ip = get_client_ip(addr, &headers);
    check_invite_network(&state, client_ip)?;

    if !state.global_bucket.has_capacity() {
        let retry_after = state.global_bucket.retry_after_seconds();
        warn!(
            "Invite challenge refused: global ceiling reached ({}/{}), IP: {}",
            state.global_bucket.current(),
            state.global_bucket.limit(),
            client_ip
        );
        return Err(invite_error(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many invite requests right now. Please try again shortly.",
            retry_after,
        ));
    }

    match state.rate_limiter.get_retry_after(client_ip) {
        Ok(Some(retry_after)) => {
            return Err(invite_error(
                StatusCode::TOO_MANY_REQUESTS,
                per_ip_limit_message(&state),
                Some(retry_after),
            ));
        }
        Ok(None) => {}
        Err(e) => {
            error!("Rate limiter error while issuing challenge: {e:?}");
            return Err(invite_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Internal server error. Please try again later.",
                None,
            ));
        }
    }

    Ok(Json(state.pow.issue(
        state.global_bucket.current(),
        state.ban_wave.is_active(),
    )))
}

async fn create_room_invite(
    State(state): State<InviteState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<CreateInviteRequest>,
) -> Result<Json<CreateInviteResponse>, (StatusCode, Json<InviteErrorResponse>)> {
    let client_ip = get_client_ip(addr, &headers);
    check_invite_network(&state, client_ip)?;
    info!("Received create-invite request from IP: {}", client_ip);

    let proof_id = match state
        .pow
        .verify_and_consume(&request.challenge, request.nonce)
    {
        Ok(id) => id,
        Err(e) => {
            let status = match e {
                PowError::Expired => StatusCode::GONE,
                PowError::Reused => StatusCode::CONFLICT,
                PowError::Lock => StatusCode::INTERNAL_SERVER_ERROR,
                _ => StatusCode::BAD_REQUEST,
            };
            warn!("Invalid invite proof from {}: {}", client_ip, e);
            return Err(invite_error(
                status,
                "The invite verification could not be completed. Please try again.",
                None,
            ));
        }
    };

    // The global bucket is the final safety valve. Acquire it atomically before
    // recording the per-IP allowance, and refund it on all downstream failures.
    if !state.global_bucket.try_acquire() {
        state.pow.release(&proof_id);
        let retry_after = state.global_bucket.retry_after_seconds();
        warn!(
            "Invite refused at acquire: global ceiling reached ({}/{}), IP: {}",
            state.global_bucket.current(),
            state.global_bucket.limit(),
            client_ip
        );
        return Err(invite_error(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many invite requests right now. Please try again shortly.",
            retry_after,
        ));
    }

    match state.rate_limiter.check_and_record(client_ip) {
        Ok(true) => {}
        Ok(false) => {
            state.global_bucket.release();
            state.pow.release(&proof_id);
            let retry_after = state.rate_limiter.get_retry_after(client_ip).ok().flatten();
            info!(
                "Rate limited IP: {}, retry_after: {:?}",
                client_ip, retry_after
            );
            return Err(invite_error(
                StatusCode::TOO_MANY_REQUESTS,
                per_ip_limit_message(&state),
                retry_after,
            ));
        }
        Err(e) => {
            state.global_bucket.release();
            state.pow.release(&proof_id);
            error!("Rate limiter error: {:?}", e);
            return Err(invite_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Internal server error. Please try again later.",
                None,
            ));
        }
    }

    match invite::create_invitation(&state.room_owner_vk, &state.inviter_signing_key) {
        Ok(created) => {
            info!(
                "Generated invite for IP: {} member_id={}",
                client_ip, created.member_id
            );
            // The log line above still links the two, so the invite stands.
            if let Err(e) = state.blocklist.record_invite(&created.member_id, client_ip) {
                error!("Could not record the invite for ban counting: {e}");
            }
            Ok(Json(CreateInviteResponse {
                invite_code: created.code,
                room_name: state.room_name.clone(),
            }))
        }
        Err(e) => {
            error!("Failed to generate invite: {:?}", e);
            state.global_bucket.release();
            state.pow.release(&proof_id);
            Err(invite_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to generate invite. Please try again later.",
                None,
            ))
        }
    }
}

pub fn get_routes() -> Router {
    Router::new()
        .route("/", get(index))
        .route("/message", get(get_message))
        .route("/sign-certificate", post(sign_certificate_route))
        .route("/create-donation", post(create_donation))
        .route("/update-donation", post(update_donation))
        .route(
            "/check-payment-status/:payment_intent_id",
            get(check_payment_status_route),
        )
        .route(
            "/notary-certificate/:payment_intent_id",
            get(notary_certificate_route),
        )
        .layer(CorsLayer::permissive())
}

/// Get routes that require invite state (for River room invites)
pub fn get_invite_routes(state: InviteState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin([
            HeaderValue::from_static("https://freenet.org"),
            HeaderValue::from_static("https://www.freenet.org"),
            HeaderValue::from_static("http://localhost:1313"),
            HeaderValue::from_static("http://127.0.0.1:1313"),
        ])
        .allow_methods([Method::GET, Method::POST])
        .allow_headers([CONTENT_TYPE]);
    Router::new()
        .route("/invite-challenge", get(get_invite_challenge))
        .route("/create-invite", post(create_room_invite))
        .with_state(state)
        .layer(cors)
}

#[cfg(test)]
mod invite_handler_tests {
    /// #4 client-IP keying behind the caddy reverse proxy (2026-08-28 regression).
    ///
    /// When gkapi moved from vega (direct :443) to nova (behind caddy), every
    /// request arrived from 127.0.0.1, so ALL users collapsed into ONE rate-limit
    /// bucket and the 5th invite in the window was refused for everyone. These
    /// cases pin both halves of the fix: the real client is recovered behind the
    /// proxy, AND a client-supplied header is still not trusted.
    #[test]
    fn client_ip_trusts_forwarded_for_only_from_loopback() {
        use std::net::{Ipv4Addr, SocketAddr};

        let loopback = SocketAddr::from((Ipv4Addr::LOCALHOST, 40000));
        let external = SocketAddr::from((Ipv4Addr::new(203, 0, 113, 7), 40000));

        let mut hdr = HeaderMap::new();
        hdr.insert("x-forwarded-for", "9.9.9.9, 198.51.100.4".parse().unwrap());

        // Behind the proxy: caddy APPENDS the true peer, so the RIGHTMOST entry
        // wins. Taking the leftmost would trust the attacker-supplied 9.9.9.9.
        assert_eq!(
            get_client_ip(loopback, &hdr),
            "198.51.100.4".parse::<IpAddr>().unwrap(),
            "rightmost XFF entry must win behind the proxy"
        );

        // Direct internet peer: header is fully client-controlled, ignore it.
        assert_eq!(
            get_client_ip(external, &hdr),
            external.ip(),
            "XFF must never be trusted from a non-loopback peer"
        );

        // A PRIVATE address is not loopback either. Without this case, widening
        // the guard to `is_loopback() || is_private()` passes — and nova has
        // other hosts on its networks.
        let private = SocketAddr::from((Ipv4Addr::new(10, 0, 0, 1), 40000));
        assert_eq!(
            get_client_ip(private, &hdr),
            private.ip(),
            "only LOOPBACK is the trusted proxy; private ranges are not"
        );

        // TWO separate X-Forwarded-For header lines. `get()` returns the FIRST,
        // which is the client-supplied one; only the last line is caddy's.
        // Caddy folds duplicates today, so this is defence against that
        // behaviour changing rather than a live hole.
        let mut two_lines = HeaderMap::new();
        two_lines.append("x-forwarded-for", "9.9.9.9".parse().unwrap());
        two_lines.append("x-forwarded-for", "198.51.100.4".parse().unwrap());
        assert_eq!(
            get_client_ip(loopback, &two_lines),
            "198.51.100.4".parse::<IpAddr>().unwrap(),
            "with duplicate XFF lines the LAST is the proxy's; the first is attacker-supplied"
        );

        // A dual-stack listener presents an EXTERNAL v4 client as IPv4-mapped
        // too, not only loopback. Widening the guard to "any IPv4-mapped
        // address" passes every other case in this test and is then blanket
        // X-Forwarded-For trust, because under that listener EVERY v4 client
        // arrives mapped.
        let mapped_external: SocketAddr = "[::ffff:203.0.113.7]:40000".parse().unwrap();
        assert_eq!(
            get_client_ip(mapped_external, &hdr),
            mapped_external.ip(),
            "an IPv4-MAPPED external peer is still external; XFF must be ignored"
        );

        // A dual-stack listener presents loopback as IPv4-mapped IPv6. If this
        // is not unmapped, the header is ignored and every user collapses into
        // one bucket — the original bug, reintroduced through a different
        // address representation.
        let mapped: SocketAddr = "[::ffff:127.0.0.1]:40000".parse().unwrap();
        assert!(
            !mapped.ip().is_loopback(),
            "precondition: raw is_loopback is false here"
        );
        assert_eq!(
            get_client_ip(mapped, &hdr),
            "198.51.100.4".parse::<IpAddr>().unwrap(),
            "IPv4-mapped loopback must be treated as loopback"
        );

        // If caddy's appended value is unparseable we must NOT fall back to an
        // earlier, attacker-supplied entry. Taking the rightmost PARSEABLE entry
        // instead of the rightmost entry would hand back 9.9.9.9 here.
        let mut trailing_junk = HeaderMap::new();
        trailing_junk.insert("x-forwarded-for", "9.9.9.9, not-an-ip".parse().unwrap());
        assert_eq!(
            get_client_ip(loopback, &trailing_junk),
            loopback.ip(),
            "unparseable rightmost entry must fall back to the peer, never to an earlier entry"
        );

        // Loopback with no/!unparseable header falls back to the peer.
        assert_eq!(get_client_ip(loopback, &HeaderMap::new()), loopback.ip());
        let mut junk = HeaderMap::new();
        junk.insert("x-forwarded-for", "not-an-ip".parse().unwrap());
        assert_eq!(get_client_ip(loopback, &junk), loopback.ip());
    }

    use super::*;
    use crate::invite_pow::{valid_proof, PowManager};
    use tempfile::TempDir;

    fn state_with(dir: &TempDir, exits: &[&str], ceiling: usize) -> InviteState {
        let cache = dir.path().join("exits.txt");
        std::fs::write(&cache, exits.join("\n")).unwrap();
        let mut seed = [0u8; 32];
        seed[0] = 7;
        let signing_key = SigningKey::from_bytes(&seed);
        let ban_wave = Arc::new(BanWave::new(dir.path()));
        InviteState {
            rate_limiter: Arc::new(RateLimiter::new(dir.path().join("rl.json"), 24)),
            global_bucket: Arc::new(
                AggregateBucket::new(ceiling, 60).with_ban_wave(Arc::clone(&ban_wave)),
            ),
            pow: Arc::new(PowManager::new(4)),
            tor_exits: Arc::new(TorExitList::new(Some(cache))),
            blocklist: Arc::new(InviteBlocklist::new(dir.path())),
            ban_wave,
            room_owner_vk: signing_key.verifying_key(),
            inviter_signing_key: signing_key,
            room_name: "Test Room".to_string(),
        }
    }

    fn addr(ip: &str) -> SocketAddr {
        SocketAddr::new(ip.parse().unwrap(), 12345)
    }

    fn solve(challenge: PowChallenge) -> CreateInviteRequest {
        let id: [u8; 16] = hex::decode(&challenge.challenge)
            .unwrap()
            .try_into()
            .unwrap();
        let nonce = (0..u64::MAX)
            .find(|nonce| valid_proof(&id, *nonce, challenge.difficulty))
            .unwrap();
        CreateInviteRequest { challenge, nonce }
    }

    async fn challenge(state: &InviteState, ip: &str) -> Result<PowChallenge, StatusCode> {
        get_invite_challenge(
            State(state.clone()),
            ConnectInfo(addr(ip)),
            HeaderMap::new(),
        )
        .await
        .map(|response| response.0.challenge)
        .map_err(|(status, _)| status)
    }

    async fn request_with(
        state: &InviteState,
        ip: &str,
        request: CreateInviteRequest,
    ) -> StatusCode {
        match create_room_invite(
            State(state.clone()),
            ConnectInfo(addr(ip)),
            HeaderMap::new(),
            Json(request),
        )
        .await
        {
            Ok(_) => StatusCode::OK,
            Err((code, _)) => code,
        }
    }

    async fn request(state: &InviteState, ip: &str) -> StatusCode {
        let proof = solve(challenge(state, ip).await.unwrap());
        request_with(state, ip, proof).await
    }

    #[tokio::test]
    async fn a_ban_wave_makes_invites_harder_and_fewer() {
        // 0: no ceiling, except during a wave.
        for ceiling in [0, 1000] {
            let dir = tempfile::tempdir().unwrap();
            let state = state_with(&dir, &["185.220.101.1"], ceiling);
            let now = chrono::Utc::now().timestamp() as u64;
            assert_eq!(
                challenge(&state, "198.51.100.4").await.unwrap().difficulty,
                4
            );

            state.ban_wave.update(vec![now; 5], now).unwrap();
            assert_eq!(
                challenge(&state, "198.51.100.4").await.unwrap().difficulty,
                22
            );
            // One proof from before the wave, and then the hour's 30 invites.
            let spare = solve(state.pow.issue(0, false).challenge);
            for _ in 0..30 {
                assert!(state.global_bucket.try_acquire());
            }
            let refused = StatusCode::TOO_MANY_REQUESTS;
            assert_eq!(
                challenge(&state, "198.51.100.4").await.unwrap_err(),
                refused
            );
            assert_eq!(request_with(&state, "198.51.100.4", spare).await, refused);

            state.ban_wave.update(vec![], now).unwrap();
            assert_eq!(request(&state, "198.51.100.4").await, StatusCode::OK);
        }
    }

    /// The service as `main` sets it up, restarted during a wave.
    #[tokio::test]
    async fn a_ban_wave_holds_through_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let exits = dir.path().join("exits.txt");
        std::fs::write(&exits, "185.220.101.1").unwrap();
        let ends = chrono::Utc::now().timestamp() + 600;
        std::fs::write(dir.path().join("ban_wave_ends.txt"), ends.to_string()).unwrap();
        let key = SigningKey::from_bytes(&[7; 32]);
        let state = InviteState::new(
            dir.path().join("rl.json"),
            Some(exits),
            Some(1000),
            None,
            16,
            key.verifying_key(),
            key,
            "Test Room".to_string(),
        );
        assert_eq!(state.global_bucket.limit(), 30);
        let challenge = challenge(&state, "198.51.100.4").await.unwrap();
        assert_eq!(challenge.difficulty, 22);
    }

    /// Same as `challenge`/`request_with`, but arriving the way production
    /// traffic actually does: from the loopback proxy, with the real client in
    /// `X-Forwarded-For`. The plain helpers above always pass an EMPTY header
    /// map, so they cannot detect a handler that stops forwarding headers —
    /// which is exactly the bug this file's `get_client_ip` exists to fix.
    fn proxied(forwarded: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert("x-forwarded-for", forwarded.parse().unwrap());
        h
    }

    async fn request_proxied(state: &InviteState, forwarded: &str) -> StatusCode {
        // The challenge endpoint is rate-limited on the SAME key, so a limited
        // client is refused here rather than at create time. Propagate that
        // status instead of unwrapping — being refused a challenge IS the limit
        // working, and unwrapping would turn the expected outcome into a panic.
        let challenge = match get_invite_challenge(
            State(state.clone()),
            ConnectInfo(addr("127.0.0.1")),
            proxied(forwarded),
        )
        .await
        {
            Ok(r) => r.0.challenge,
            Err((status, _)) => return status,
        };
        let proof = solve(challenge);
        match create_room_invite(
            State(state.clone()),
            ConnectInfo(addr("127.0.0.1")),
            proxied(forwarded),
            Json(proof),
        )
        .await
        {
            Ok(_) => StatusCode::OK,
            Err((code, _)) => code,
        }
    }

    /// Pins the HANDLER WIRING, not just the helper.
    ///
    /// The unit test on `get_client_ip` proves the helper is correct, and the
    /// helper was never the fragile part: the production bug was that every
    /// request keyed on the proxy address, collapsing ALL users into one
    /// bucket. Mutating both call sites to pass `&HeaderMap::new()` reproduces
    /// that bug exactly, and every other test in this module still passes — so
    /// without this test the suite is green on the shipped defect.
    ///
    /// Two distinct forwarded clients must therefore get INDEPENDENT budgets.
    #[tokio::test]
    async fn forwarded_clients_get_independent_budgets_through_the_proxy() {
        let dir = tempfile::tempdir().unwrap();
        // Non-empty exit list: an empty one fails closed with 503, as
        // `missing_tor_list_fails_closed` pins. Neither forwarded client is on it.
        let state = state_with(&dir, &["185.220.101.1"], 100);

        // One client exhausts its own allowance.
        for i in 0..MAX_INVITES_PER_WINDOW {
            assert_eq!(
                request_proxied(&state, "198.51.100.4").await,
                StatusCode::OK,
                "invite {i} for the first forwarded client should be allowed"
            );
        }
        assert_eq!(
            request_proxied(&state, "198.51.100.4").await,
            StatusCode::TOO_MANY_REQUESTS,
            "first forwarded client must be limited after its allowance"
        );

        // A DIFFERENT forwarded client must be unaffected. If the handlers stop
        // passing headers through, both collapse onto the proxy address and
        // this is TOO_MANY_REQUESTS instead.
        assert_eq!(
            request_proxied(&state, "203.0.113.9").await,
            StatusCode::OK,
            "a different forwarded client must have its own budget;              failure here means the handlers are keying on the proxy address"
        );
    }

    /// The challenge endpoint applies the Tor check to the client IP, so behind
    /// the proxy it must apply it to the FORWARDED client. Pinned separately
    /// from the per-IP limit below: they are distinct consumers of `client_ip`
    /// at `get_invite_challenge`, and a single test covering both can be
    /// "repaired" by deleting the half that broke.
    #[tokio::test]
    async fn tor_exit_behind_the_proxy_is_blocked_before_work_is_issued() {
        let dir = tempfile::tempdir().unwrap();
        let state = state_with(&dir, &["185.220.101.1"], 100);
        let status = get_invite_challenge(
            State(state.clone()),
            ConnectInfo(addr("127.0.0.1")),
            proxied("185.220.101.1"),
        )
        .await
        .map(|_| StatusCode::OK)
        .unwrap_or_else(|(status, _)| status);
        assert_eq!(
            status,
            StatusCode::FORBIDDEN,
            "a Tor exit arriving via X-Forwarded-For must be refused at the challenge, \
             exactly as tor_is_blocked_before_work_is_issued requires for a direct peer"
        );
        assert_eq!(
            state.global_bucket.current(),
            0,
            "no work should have been issued"
        );
    }

    /// The challenge endpoint's per-IP pre-check must key on the FORWARDED
    /// client. `forwarded_clients_get_independent_budgets_through_the_proxy`
    /// cannot see this: create's own 429 is the same observable status, so it
    /// stays green when the challenge wrongly returns 200.
    #[tokio::test]
    async fn challenge_applies_the_per_ip_limit_to_the_forwarded_client() {
        let dir = tempfile::tempdir().unwrap();
        let state = state_with(&dir, &["185.220.101.1"], 100);
        for _ in 0..MAX_INVITES_PER_WINDOW {
            assert_eq!(
                request_proxied(&state, "198.51.100.4").await,
                StatusCode::OK
            );
        }
        let status = get_invite_challenge(
            State(state.clone()),
            ConnectInfo(addr("127.0.0.1")),
            proxied("198.51.100.4"),
        )
        .await
        .map(|_| StatusCode::OK)
        .unwrap_or_else(|(status, _)| status);
        assert_eq!(
            status,
            StatusCode::TOO_MANY_REQUESTS,
            "an exhausted forwarded client must be refused AT THE CHALLENGE, \
             not merely at create"
        );
    }

    #[tokio::test]
    async fn tor_is_blocked_before_work_is_issued() {
        let dir = tempfile::tempdir().unwrap();
        let state = state_with(&dir, &["185.220.101.1"], 100);
        assert_eq!(
            challenge(&state, "185.220.101.1").await.unwrap_err(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(state.global_bucket.current(), 0);
    }

    #[tokio::test]
    async fn blocked_address_gets_neither_challenge_nor_invite() {
        let dir = tempfile::tempdir().unwrap();
        let state = state_with(&dir, &["185.220.101.1"], 100);
        let proof = solve(challenge(&state, "203.0.113.1").await.unwrap());
        std::fs::write(dir.path().join("invite_blocklist.txt"), "203.0.113.1\n").unwrap();

        assert_eq!(
            request_with(&state, "203.0.113.1", proof).await,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            challenge(&state, "203.0.113.1").await.unwrap_err(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(state.global_bucket.current(), 0);
        assert_eq!(request(&state, "203.0.113.2").await, StatusCode::OK);

        let time = |hours| (chrono::Utc::now() + chrono::Duration::hours(hours)).to_rfc3339();
        std::fs::write(
            dir.path().join("invite_blocklist.txt"),
            format!(
                "203.0.113.0/24 until={}\n203.0.114.0/24 until={}\n",
                time(1),
                time(-1)
            ),
        )
        .unwrap();
        assert_eq!(
            challenge(&state, "203.0.113.3").await.unwrap_err(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(request(&state, "203.0.114.3").await, StatusCode::OK);
    }

    #[tokio::test]
    async fn issued_invite_is_recorded_for_ban_counting() {
        let dir = tempfile::tempdir().unwrap();
        let state = state_with(&dir, &["185.220.101.1"], 100);
        assert_eq!(request(&state, "2001:db8:1:2::5").await, StatusCode::OK);

        let recorded = std::fs::read_to_string(dir.path().join("invite_members.txt")).unwrap();
        let fields: Vec<_> = recorded.split_whitespace().collect();
        let [member_id, address, time] = fields[..] else {
            panic!("{recorded}");
        };
        assert_eq!(member_id.len(), 8);
        assert_eq!(address, "2001:db8:1:2::");
        let age = chrono::Utc::now().timestamp() - time.parse::<i64>().unwrap();
        assert!((0..60).contains(&age), "{recorded}");
    }

    #[tokio::test]
    async fn missing_tor_list_fails_closed() {
        let dir = tempfile::tempdir().unwrap();
        let state = state_with(&dir, &[], 100);
        assert_eq!(
            challenge(&state, "203.0.113.1").await.unwrap_err(),
            StatusCode::SERVICE_UNAVAILABLE
        );
    }

    #[tokio::test]
    async fn valid_proof_is_required_and_single_use() {
        let dir = tempfile::tempdir().unwrap();
        let state = state_with(&dir, &["185.220.101.1"], 100);
        let proof = solve(challenge(&state, "203.0.113.1").await.unwrap());
        let replay = CreateInviteRequest {
            challenge: proof.challenge.clone(),
            nonce: proof.nonce,
        };
        assert_eq!(
            request_with(&state, "203.0.113.1", proof).await,
            StatusCode::OK
        );
        assert_eq!(
            request_with(&state, "203.0.113.1", replay).await,
            StatusCode::CONFLICT
        );
        assert_eq!(state.global_bucket.current(), 1);
    }

    #[tokio::test]
    async fn global_ceiling_holds_across_rotating_non_tor_ips() {
        let dir = tempfile::tempdir().unwrap();
        let state = state_with(&dir, &["185.220.101.1"], 3);
        for i in 1..=3 {
            assert_eq!(
                request(&state, &format!("203.0.113.{i}")).await,
                StatusCode::OK
            );
        }
        assert_eq!(
            challenge(&state, "203.0.113.4").await.unwrap_err(),
            StatusCode::TOO_MANY_REQUESTS
        );
        assert_eq!(state.global_bucket.current(), 3);
    }

    /// The configured limit has to reach both handlers and what the refused
    /// user is told, not only the limiter.
    #[tokio::test]
    async fn configured_per_ip_limit_is_enforced_and_reported() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = state_with(&dir, &["185.220.101.1"], 100);
        let limit = MAX_INVITES_PER_WINDOW + 2;
        state.rate_limiter = Arc::new(
            RateLimiter::new(dir.path().join("configured.json"), 24).with_max_per_window(limit),
        );
        // Taken while the allowance remains, to reach create's own refusal.
        let spare_proof = solve(
            state
                .pow
                .issue(state.global_bucket.current(), false)
                .challenge,
        );

        for i in 0..limit {
            assert_eq!(
                request_proxied(&state, "198.51.100.4").await,
                StatusCode::OK,
                "invite {i} of {limit} should be allowed"
            );
        }
        let (status, body) = get_invite_challenge(
            State(state.clone()),
            ConnectInfo(addr("127.0.0.1")),
            proxied("198.51.100.4"),
        )
        .await
        .expect_err("the allowance is used up");
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert!(
            body.error.contains(&format!("up to {limit} invites")),
            "the refusal must state the configured limit, got: {}",
            body.error
        );

        let refused = create_room_invite(
            State(state.clone()),
            ConnectInfo(addr("127.0.0.1")),
            proxied("198.51.100.4"),
            Json(spare_proof),
        )
        .await;
        let Err((status, body)) = refused else {
            panic!("the allowance is used up, so create must refuse");
        };
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert!(
            body.error.contains(&format!("up to {limit} invites")),
            "create's refusal must state the configured limit, got: {}",
            body.error
        );
    }

    #[tokio::test]
    async fn per_ip_rejection_refunds_global_capacity_and_proof() {
        let dir = tempfile::tempdir().unwrap();
        let state = state_with(&dir, &["185.220.101.1"], 100);
        for _ in 0..MAX_INVITES_PER_WINDOW {
            assert_eq!(request(&state, "203.0.113.1").await, StatusCode::OK);
        }
        let proof = solve(
            state
                .pow
                .issue(state.global_bucket.current(), false)
                .challenge,
        );
        assert_eq!(
            request_with(&state, "203.0.113.1", proof).await,
            StatusCode::TOO_MANY_REQUESTS
        );
        assert_eq!(state.global_bucket.current(), MAX_INVITES_PER_WINDOW);
    }

    #[test]
    fn startup_seed_excludes_historical_tor_issuance() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("exits.txt");
        std::fs::write(&cache, "185.220.101.1\n").unwrap();
        let now = chrono::Utc::now().to_rfc3339();
        std::fs::write(
            dir.path().join("rl.json"),
            serde_json::json!({
                "invites": {
                    "185.220.101.1": [now.clone()],
                    "203.0.113.1": [now]
                }
            })
            .to_string(),
        )
        .unwrap();
        let signing_key = SigningKey::from_bytes(&[7; 32]);
        let state = InviteState::new(
            dir.path().join("rl.json"),
            Some(cache),
            Some(200),
            None,
            4,
            signing_key.verifying_key(),
            signing_key,
            "Test Room".to_string(),
        );
        assert_eq!(state.global_bucket.current(), 1);
    }
}

#[cfg(test)]
mod payment_intent_id_route_tests {
    use super::*;

    const MALFORMED: [&str; 5] = ["", "pi_", "pi_abc-def", "pi_abc def", "cus_123"];

    /// The status and `error` message a DonationError is sent to the client as.
    async fn rendered(e: DonationError) -> (StatusCode, String) {
        let response = e.into_response();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        (status, body["error"].as_str().unwrap().to_string())
    }

    /// The format check runs before STRIPE_SECRET_KEY is read, so a malformed
    /// id is a 400 here without Stripe being configured or contacted.
    #[tokio::test]
    async fn update_donation_refuses_malformed_ids() {
        for id in MALFORMED {
            let result = update_donation(Json(UpdateDonationRequest {
                payment_intent_id: id.to_string(),
                amount: 100,
            }))
            .await;
            let error = match result {
                Ok(_) => panic!("{id:?} was accepted by update-donation"),
                Err(e) => rendered(e).await,
            };
            assert_eq!(
                error,
                (
                    StatusCode::BAD_REQUEST,
                    "Invalid payment reference".to_string()
                ),
                "{id:?}"
            );
        }
    }

    #[tokio::test]
    async fn check_payment_status_refuses_malformed_ids() {
        for id in MALFORMED {
            let error = match check_payment_status_route(Path(id.to_string())).await {
                Ok(_) => panic!("{id:?} was accepted by check-payment-status"),
                Err(e) => rendered(e).await,
            };
            assert_eq!(
                error,
                (
                    StatusCode::BAD_REQUEST,
                    "Invalid payment reference".to_string()
                ),
                "{id:?}"
            );
        }
    }

    /// donation-success.js relies on these: it discards its key on a 409 that
    /// mentions a different notary certificate, and offers a reload on a 5xx.
    #[test]
    fn signing_errors_tell_the_success_page_whether_to_keep_its_key() {
        let response = |e| {
            let (status, Json(body)) = certificate_error_response(e);
            (status, body.error.contains("different notary certificate"))
        };
        let conflict = StatusCode::CONFLICT;
        let server_error = StatusCode::INTERNAL_SERVER_ERROR;
        assert_eq!(response(CertificateError::NotaryMismatch), (conflict, true));
        assert_eq!(
            response(CertificateError::CertificateAlreadySigned),
            (conflict, false)
        );
        assert_eq!(
            response(CertificateError::PaymentMethodMissing),
            (StatusCode::BAD_REQUEST, false)
        );
        for e in [
            CertificateError::KeyError(String::new()),
            CertificateError::StripeError(stripe::StripeError::Timeout),
        ] {
            assert_eq!(response(e), (server_error, false));
        }
    }

    #[tokio::test]
    async fn sign_certificate_route_maps_malformed_ids_to_400() {
        let request: SignCertificateRequest = serde_json::from_value(serde_json::json!({
            "payment_intent_id": "pi_abc-def",
            "blinded_ghost_key_base64": "",
        }))
        .unwrap();
        let (status, Json(body)) = sign_certificate_route(Json(request))
            .await
            .expect_err("a malformed id was accepted");
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body.error, "Invalid payment reference");
    }
}
