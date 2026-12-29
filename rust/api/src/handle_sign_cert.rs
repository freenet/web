use std::collections::HashMap;
use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

use ghostkey_lib::blind_rsa::BlindMessage as BlindedMessage;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use stripe::{Client, PaymentIntent, PaymentIntentStatus};

use ghostkey_lib::armorable::Armorable;
use ghostkey_lib::notary_certificate::NotaryCertificateV1;

use crate::delegates::{
    notary_dir, quoted_notary_in, sign_with_notary_key, Notary, NOTARY_PERIOD_METADATA_KEY,
};
pub use crate::errors::CertificateError;

/// How long to wait for Stripe to mark a payment. The Stripe client has no
/// timeout of its own, and while we wait the donor cannot retry. Generous,
/// because Stripe should have finished or given up before we release the claim.
const MARK_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Deserialize)]
pub struct SignCertificateRequest {
    payment_intent_id: String,
    blinded_ghost_key_base64: String,
    /// The notary certificate the client blinded against. Optional because
    /// browser JS cached from before this field existed does not send it.
    #[serde(default)]
    notary_certificate_base64: Option<String>,
}

/// HTTP response for successful certificate signing.
///
/// During the 0.2.0 rename transition the notary certificate is emitted in
/// BOTH `delegate_certificate_base64` (legacy) and `notary_certificate_base64`
/// (canonical) fields with identical values. This lets already-cached browser
/// JS (which only reads the legacy name) keep working while freshly served
/// JS picks up the new field. The legacy field is slated for removal in a
/// future release. See freenet/web#24.
#[derive(Debug, Serialize)]
pub struct SignCertificateResponse {
    pub blind_signature_base64: String,
    pub delegate_certificate_base64: String,
    pub notary_certificate_base64: String,
    pub amount: u64,
}

pub async fn sign_certificate(
    request: SignCertificateRequest,
) -> Result<SignCertificateResponse, CertificateError> {
    log::info!(
        "Starting sign_certificate function with request: {:?}",
        request
    );
    log::debug!("Current working directory: {:?}", std::env::current_dir());
    log::debug!("HOME environment variable: {:?}", std::env::var("HOME"));

    // Accept only well-formed PaymentIntent ids. Checked first, before any
    // other work is done for the request.
    if !crate::payment_claim::is_payment_intent_id(&request.payment_intent_id) {
        log::warn!("Rejected sign-certificate request with a malformed PaymentIntent id");
        return Err(CertificateError::InvalidPaymentIntentId);
    }

    let stripe_secret_key = std::env::var("STRIPE_SECRET_KEY").map_err(|e| {
        log::error!("Environment variable STRIPE_SECRET_KEY not found: {}", e);
        log::error!(
            "Current environment variables: {:?}",
            std::env::vars().collect::<Vec<_>>()
        );
        CertificateError::KeyError("STRIPE_SECRET_KEY environment variable not set".to_string())
    })?;

    log::info!("STRIPE_SECRET_KEY found");
    let client = Client::new(stripe_secret_key);

    sign_certificate_with(client, &notary_dir()?, request).await
}

/// [`sign_certificate`] once the id is known to be well-formed, against a given
/// Stripe client and notary directory so tests can supply their own.
async fn sign_certificate_with(
    client: Client,
    notary_dir: &Path,
    request: SignCertificateRequest,
) -> Result<SignCertificateResponse, CertificateError> {
    // Take an exclusive claim on this PaymentIntent and hold it until it is
    // marked. The `certificate_signed` check below and the update that
    // sets it are two separate Stripe calls with nothing atomic between them,
    // so without this, concurrent requests carrying the same PaymentIntent all
    // observe an unset flag and all go on to sign, minting several Ghost Keys
    // from one donation. See the payment_claim module for why that specific
    // failure matters more than an ordinary double-submit.
    let claim = crate::payment_claim::claim(&request.payment_intent_id).await;

    // Verify payment intent
    let pi = PaymentIntent::retrieve(
        &client,
        &stripe::PaymentIntentId::from_str(&request.payment_intent_id)?,
        &[],
    )
    .await
    .map_err(|e| {
        log::error!("Failed to retrieve PaymentIntent: {:?}", e);
        CertificateError::StripeError(e)
    })?;

    log::info!("Retrieved PaymentIntent: {:?}", pi);
    log::info!("PaymentIntent status: {:?}", pi.status);

    // Require the retrieved PaymentIntent to be the one requested.
    if pi.id.as_str() != request.payment_intent_id {
        log::error!(
            "Retrieved PaymentIntent {} does not match the requested id",
            pi.id
        );
        return Err(CertificateError::InvalidPaymentIntentId);
    }

    match pi.status {
        PaymentIntentStatus::Succeeded => {
            // Proceed with certificate signing
        }
        PaymentIntentStatus::RequiresPaymentMethod => {
            log::error!("Payment method is missing. Status: {:?}", pi.status);
            return Err(CertificateError::PaymentMethodMissing);
        }
        _ => {
            log::error!("Payment not successful. Status: {:?}", pi.status);
            return Err(CertificateError::PaymentNotSuccessful);
        }
    }

    // Parse the caller-supplied key BEFORE marking the PaymentIntent as spent.
    // A malformed request is the caller's mistake and must not consume the
    // donation.
    let blinded_ghostkey =
        BlindedMessage::from_base64(&request.blinded_ghost_key_base64).map_err(|e| {
            log::error!("Error in from_base64: {:?}", e);
            CertificateError::MiscError(e.to_string())
        })?;

    // `certificate_signed` holds the hash of the blinded key the donation was
    // spent on. Signing that same key again yields the same signature, not a
    // second Ghost Key, so a donor whose response was lost can ask again. Any
    // other key is refused, as is every key if the mark predates the hash and
    // says only "true".
    let key_hash = hex::encode(Sha256::digest(&blinded_ghostkey.0));
    let already_marked = match pi.metadata.get("certificate_signed") {
        None => false,
        Some(mark) if *mark == key_hash => true,
        Some(_) => {
            log::warn!("Certificate already signed for PaymentIntent: {}", pi.id);
            return Err(CertificateError::CertificateAlreadySigned);
        }
    };

    let amount_cents = pi.amount as u64;
    let amount_dollars = amount_cents / 100;

    // Sign with the pair this donation was quoted from (see
    // NOTARY_PERIOD_METADATA_KEY), not whichever is current now. Loaded before
    // marking the PaymentIntent spent, so a missing key cannot consume it.
    let notary = quoted_notary_in(
        notary_dir,
        amount_dollars,
        pi.metadata
            .get(NOTARY_PERIOD_METADATA_KEY)
            .map(String::as_str),
    )?;

    // Refuse a mismatch now, while the donation can still be retried. Signing
    // anyway would spend it on a signature that cannot unblind.
    if !client_blinded_against(request.notary_certificate_base64.as_deref(), &notary)? {
        log::error!(
            "PaymentIntent {} was blinded against a different or unstated notary \
             certificate than it was quoted; refusing (already signed: {})",
            pi.id,
            already_marked
        );
        // NotaryMismatch tells the success page that the donation is unspent,
        // so it can discard its key and make another.
        return Err(if already_marked {
            CertificateError::CertificateAlreadySigned
        } else {
            CertificateError::NotaryMismatch
        });
    }

    // Sign before marking, so a failure to sign leaves the donation unspent.
    // The signature must not leave this function until the mark is set.
    let response = sign_payment(&blinded_ghostkey, &notary, amount_cents)?;

    if already_marked {
        log::info!("Signed the same key again for PaymentIntent {}", pi.id);
        return Ok(response);
    }

    // Mark the payment intent as used for certificate signing. In its own task,
    // which owns the claim: axum drops this future if the client disconnects,
    // and releasing the claim while Stripe may still be applying the mark would
    // let another request see the donation unspent and sign a second key. That
    // can still happen if the update fails here and yet Stripe applies it later.
    let mut metadata = HashMap::new();
    metadata.insert("certificate_signed".to_string(), key_hash);
    tokio::spawn(async move {
        let params = stripe::UpdatePaymentIntent {
            metadata: Some(metadata),
            ..Default::default()
        };
        let update = PaymentIntent::update(&client, &pi.id, params);
        let marked = tokio::time::timeout(MARK_TIMEOUT, update)
            .await
            .unwrap_or(Err(stripe::StripeError::Timeout));
        drop(claim);
        if let Err(e) = &marked {
            // Logged here because the client may be gone.
            log::error!("Marking PaymentIntent {} as signed failed: {e:?}", pi.id);
        }
        marked
    })
    .await
    .map_err(|e| CertificateError::MiscError(format!("marking the payment failed: {e}")))??;

    Ok(response)
}

/// Whether the client's blinded key can be signed with `notary`, given the
/// certificate the client says it blinded against.
///
/// A client that does not say is success-page JS cached from before this check,
/// which blinds against shared localStorage. That is tolerated for a flat-file
/// quote (one certificate per tier, as it always was), but a scheduled quote
/// rotates, so such a client must reload first.
fn client_blinded_against(
    client_cert: Option<&str>,
    notary: &Notary,
) -> Result<bool, CertificateError> {
    match client_cert {
        Some(cert) => same_notary(cert, notary),
        None => Ok(notary.period.is_none()),
    }
}

/// Whether `client_cert` (base64, as the API handed it out) is `notary`'s
/// certificate. Compares the notary verifying key, which is what the client
/// blinds against. Something that does not parse is not it: the answer is the
/// same retryable refusal as any other mismatch.
fn same_notary(client_cert: &str, notary: &Notary) -> Result<bool, CertificateError> {
    let Ok(client_cert) = NotaryCertificateV1::from_base64(client_cert) else {
        return Ok(false);
    };
    let der = |k: &ghostkey_lib::blind_rsa::PublicKey| {
        k.to_der()
            .map_err(|e| CertificateError::MiscError(e.to_string()))
    };
    Ok(der(&client_cert.payload.notary_verifying_key)?
        == der(&notary.certificate.payload.notary_verifying_key)?)
}

/// Sign the blinded key and assemble the response.
fn sign_payment(
    blinded_ghostkey: &BlindedMessage,
    notary: &Notary,
    amount_cents: u64,
) -> Result<SignCertificateResponse, CertificateError> {
    let blind_signature =
        sign_with_notary_key(blinded_ghostkey, &notary.signing_key).map_err(|e| {
            log::error!("Error in sign_with_notary_key: {:?}", e);
            e
        })?;

    let cert_base64 = notary
        .certificate
        .to_base64()
        .map_err(|e| CertificateError::MiscError(e.to_string()))?;

    Ok(SignCertificateResponse {
        blind_signature_base64: blind_signature
            .to_base64()
            .map_err(|e| CertificateError::MiscError(e.to_string()))?,
        // Dual-emit: legacy name for cached browser JS, canonical name for
        // freshly served JS. Remove the legacy field in a future release (#24).
        delegate_certificate_base64: cert_base64.clone(),
        notary_certificate_base64: cert_base64,
        amount: amount_cents,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
    use std::sync::{Arc, Mutex};

    use axum::extract::{Form, State};
    use axum::http::StatusCode;
    use axum::routing::get;
    use axum::{Json, Router};
    use tokio::sync::Notify;

    use super::*;

    /// Strip all whitespace so the pins below survive rustfmt re-wrapping the
    /// lines they match.
    fn squeeze(s: &str) -> String {
        s.chars().filter(|c| !c.is_whitespace()).collect()
    }

    /// Production source only. Without this cut the needles match their own
    /// text in this test module and every pin passes vacuously.
    fn production_source() -> String {
        let source = include_str!("handle_sign_cert.rs");
        let production = source
            .split_once("\nmod tests {")
            .map(|(before, _)| before)
            .expect("test module marker not found; the cut below is not working");
        squeeze(production)
    }

    /// A missing notary pair or a mismatched client certificate has to fail
    /// before the payment is marked, while the donor can still retry.
    #[test]
    fn notary_is_loaded_and_checked_before_the_payment_is_marked_spent() {
        let source = production_source();

        let load_at = source
            .find(&squeeze("let notary = quoted_notary_in("))
            .expect("sign_certificate no longer loads the quoted notary");
        let check_at = source
            .find(&squeeze("CertificateError::NotaryMismatch"))
            .expect("sign_certificate no longer refuses a notary mismatch");
        let mark_at = source
            .find(&squeeze(
                r#"metadata.insert("certificate_signed".to_string(), key_hash);"#,
            ))
            .expect("the certificate_signed mark has moved or been renamed");

        assert!(
            load_at < mark_at && check_at < mark_at,
            "a missing notary pair or a mismatched client certificate must fail \
             BEFORE certificate_signed is set, while the donor can still retry"
        );
    }

    /// The claim has to be taken before the flag is read, not after. Taking it
    /// afterwards leaves exactly the read-check-write window it exists to
    /// close, and nothing else in the test suite would notice: the happy path
    /// still returns a valid certificate.
    #[test]
    fn claim_is_taken_before_the_signed_flag_is_read() {
        let source = production_source();

        let claim_at = source
            .find(&squeeze("payment_claim::claim(&request.payment_intent_id)"))
            .expect("sign_certificate no longer claims the PaymentIntent at all");
        let check_at = source
            .find(&squeeze(r#"pi.metadata.get("certificate_signed")"#))
            .expect("the certificate_signed check has moved or been renamed");

        assert!(
            claim_at < check_at,
            "the PaymentIntent claim must be taken BEFORE certificate_signed is \
             read, otherwise concurrent requests can both observe an unset flag \
             and one donation mints several Ghost Keys"
        );
    }

    /// The claim must be released only once the mark is set, by the task that
    /// sets it.
    #[test]
    fn claim_is_held_until_the_payment_is_marked() {
        let source = production_source();

        assert!(source.contains(&squeeze("let claim = crate::payment_claim::claim(")));
        assert!(source.contains(&squeeze(
            ".unwrap_or(Err(stripe::StripeError::Timeout)); drop(claim);"
        )));
    }

    /// The id format check has to run before the claim and before the first
    /// Stripe call, not somewhere later in the function.
    #[test]
    fn payment_intent_id_is_checked_before_the_claim_and_stripe() {
        let source = production_source();

        let check_at = source
            .find(&squeeze(
                "payment_claim::is_payment_intent_id(&request.payment_intent_id)",
            ))
            .expect("sign_certificate no longer checks the PaymentIntent id format");
        let claim_at = source
            .find(&squeeze("payment_claim::claim(&request.payment_intent_id)"))
            .expect("sign_certificate no longer claims the PaymentIntent at all");
        let retrieve_at = source
            .find(&squeeze("PaymentIntent::retrieve("))
            .expect("the PaymentIntent retrieval has moved or been renamed");

        assert!(
            check_at < claim_at,
            "the PaymentIntent id format must be checked before the claim is taken"
        );
        assert!(
            check_at < retrieve_at,
            "the PaymentIntent id format must be checked before calling Stripe"
        );
    }

    /// The retrieved PaymentIntent must be compared with the requested id
    /// before the PaymentIntent is marked as spent.
    #[test]
    fn retrieved_payment_intent_is_matched_before_it_is_marked() {
        let source = production_source();

        let match_at = source
            .find(&squeeze("if pi.id.as_str() != request.payment_intent_id {"))
            .expect("sign_certificate no longer checks the retrieved PaymentIntent id");
        let mark_at = source
            .find(&squeeze(
                r#"metadata.insert("certificate_signed".to_string(), key_hash);"#,
            ))
            .expect("the certificate_signed mark has moved or been renamed");

        assert!(
            match_at < mark_at,
            "the retrieved PaymentIntent must be matched against the requested \
             id before it is marked as spent"
        );
    }

    /// Malformed ids are refused without needing Stripe at all: the check runs
    /// before STRIPE_SECRET_KEY is even read, so this stays hermetic.
    #[tokio::test]
    async fn malformed_payment_intent_ids_are_refused() {
        for id in ["", "pi_", "pi_abc-def", "pi_abc def", "cus_123"] {
            let result = super::sign_certificate(super::SignCertificateRequest {
                payment_intent_id: id.to_string(),
                blinded_ghost_key_base64: String::new(),
                notary_certificate_base64: None,
            })
            .await;
            assert!(
                matches!(result, Err(super::CertificateError::InvalidPaymentIntentId)),
                "{id:?} was not refused as an invalid payment reference: {result:?}"
            );
        }
    }

    fn notary(info: &str) -> super::Notary {
        let master = ed25519_dalek::SigningKey::generate(&mut rand_core::OsRng);
        let (certificate, signing_key) =
            super::NotaryCertificateV1::new(&master, &info.to_string()).unwrap();
        super::Notary {
            certificate,
            signing_key,
            period: None,
        }
    }

    #[test]
    fn same_notary_compares_the_key_the_client_blinded_against() {
        use super::Armorable;
        let quoted = notary("quoted");
        let other = notary("other");
        let quoted_b64 = quoted.certificate.to_base64().unwrap();
        let other_b64 = other.certificate.to_base64().unwrap();

        assert!(super::same_notary(&quoted_b64, &quoted).unwrap());
        assert!(!super::same_notary(&other_b64, &quoted).unwrap());
        assert!(!super::same_notary("not a certificate", &quoted).unwrap());

        // A certificate encoded by the code before the rsa 0.10 migration, as
        // a browser that fetched it earlier sends it back.
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../gklib/tests/fixtures/blind_rsa_015");
        let old = super::Notary {
            certificate: super::NotaryCertificateV1::from_file(
                &fixtures.join("notary_certificate.pem"),
            )
            .unwrap(),
            signing_key: ghostkey_lib::blind_rsa::SecretKey::from_file(
                &fixtures.join("notary_signing_key.pem"),
            )
            .unwrap(),
            period: None,
        };
        let transcript: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(fixtures.join("transcript.json")).unwrap(),
        )
        .unwrap();
        let old_b64 = transcript["notary_certificate_base64"].as_str().unwrap();
        assert!(super::same_notary(old_b64, &old).unwrap());
        assert!(!super::same_notary(old_b64, &quoted).unwrap());
    }

    #[test]
    fn unstated_certificate_is_only_tolerated_for_flat_quotes() {
        use super::Armorable;
        let flat = notary("flat");
        let mut scheduled = notary("2026-10");
        scheduled.period = Some("2026-10".to_string());
        let scheduled_b64 = scheduled.certificate.to_base64().unwrap();
        let flat_b64 = flat.certificate.to_base64().unwrap();

        // Old cached JS sends nothing: fine on a flat quote, refused (before
        // the mark, so retryable) on a scheduled one.
        assert!(super::client_blinded_against(None, &flat).unwrap());
        assert!(!super::client_blinded_against(None, &scheduled).unwrap());
        // New JS states it: accepted exactly when it matches.
        assert!(super::client_blinded_against(Some(&scheduled_b64), &scheduled).unwrap());
        assert!(!super::client_blinded_against(Some(&flat_b64), &scheduled).unwrap());
    }

    /// A stand-in for Stripe holding one succeeded $1 PaymentIntent.
    struct FakeStripe {
        id: String,
        metadata: Mutex<HashMap<String, String>>,
        /// Apply metadata updates but answer 500, like a response lost after
        /// Stripe did the work.
        fail_updates: AtomicBool,
        /// Hold each update, unapplied, until `release_update` is notified.
        hold_updates: AtomicBool,
        update_arrived: Notify,
        release_update: Notify,
        updates: AtomicUsize,
    }

    impl FakeStripe {
        fn json(&self) -> serde_json::Value {
            serde_json::json!({
                "id": self.id,
                "object": "payment_intent",
                "amount": 100,
                "amount_capturable": 0,
                "amount_received": 100,
                "capture_method": "automatic",
                "confirmation_method": "automatic",
                "created": 0,
                "currency": "usd",
                "livemode": false,
                "metadata": *self.metadata.lock().unwrap(),
                "payment_method_types": ["card"],
                "status": "succeeded",
            })
        }

        /// Wait until a request to mark the payment arrives.
        async fn marking(&self) {
            tokio::time::timeout(Duration::from_secs(30), self.update_arrived.notified())
                .await
                .expect("the payment was never marked");
        }

        fn mark(&self) -> Option<String> {
            self.metadata
                .lock()
                .unwrap()
                .get("certificate_signed")
                .cloned()
        }
    }

    async fn retrieve(State(stripe): State<Arc<FakeStripe>>) -> Json<serde_json::Value> {
        Json(stripe.json())
    }

    async fn update(
        State(stripe): State<Arc<FakeStripe>>,
        Form(form): Form<HashMap<String, String>>,
    ) -> (StatusCode, Json<serde_json::Value>) {
        // Detached: Stripe finishes an update whose caller has gone away.
        tokio::spawn(async move {
            stripe.updates.fetch_add(1, SeqCst);
            let hold = stripe.hold_updates.load(SeqCst);
            stripe.update_arrived.notify_one();
            if hold {
                stripe.release_update.notified().await;
            }
            for (key, value) in form {
                let Some(key) = key
                    .strip_prefix("metadata[")
                    .and_then(|k| k.strip_suffix(']'))
                else {
                    continue;
                };
                let mut metadata = stripe.metadata.lock().unwrap();
                if value.is_empty() {
                    metadata.remove(key);
                } else {
                    metadata.insert(key.to_string(), value);
                }
            }
            if stripe.fail_updates.load(SeqCst) {
                let error = serde_json::json!({"error": {"type": "api_error"}});
                return (StatusCode::INTERNAL_SERVER_ERROR, Json(error));
            }
            (StatusCode::OK, Json(stripe.json()))
        })
        .await
        .unwrap()
    }

    /// One paid donation: fake Stripe, plus a notary directory to sign from.
    struct Donation {
        stripe: Arc<FakeStripe>,
        client: Client,
        notary_dir: tempfile::TempDir,
        notary: Notary,
    }

    impl Donation {
        /// `id` must be unique per test: claims are process-global.
        async fn paid(id: &str) -> Self {
            let stripe = Arc::new(FakeStripe {
                id: id.to_string(),
                metadata: Mutex::default(),
                fail_updates: AtomicBool::new(false),
                hold_updates: AtomicBool::new(false),
                update_arrived: Notify::new(),
                release_update: Notify::new(),
                updates: AtomicUsize::new(0),
            });
            let app = Router::new()
                .route("/v1/payment_intents/:id", get(retrieve).post(update))
                .with_state(stripe.clone());
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/", listener.local_addr().unwrap());
            tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

            let notary = notary("test");
            let notary_dir = tempfile::tempdir().unwrap();
            let path = |name: &str| notary_dir.path().join(name);
            notary
                .certificate
                .to_file(&path("notary_certificate_1.pem"))
                .unwrap();
            notary
                .signing_key
                .to_file(&path("notary_signing_key_1.pem"))
                .unwrap();

            Self {
                stripe,
                client: Client::from_url(url.as_str(), "sk_test"),
                notary_dir,
                notary,
            }
        }

        /// A new blinded Ghost Key, as the success page makes one.
        fn blinded_key(&self) -> String {
            let result = self
                .notary
                .certificate
                .payload
                .notary_verifying_key
                .blind(&mut blind_rng(), b"a ghost key")
                .unwrap();
            result.blind_message.to_base64().unwrap()
        }

        fn sign(
            &self,
            blinded_key: &str,
        ) -> impl std::future::Future<Output = Result<SignCertificateResponse, CertificateError>>
        {
            self.sign_against(blinded_key, &self.notary)
        }

        fn sign_against(
            &self,
            blinded_key: &str,
            notary: &Notary,
        ) -> impl std::future::Future<Output = Result<SignCertificateResponse, CertificateError>>
        {
            let request = SignCertificateRequest {
                payment_intent_id: self.stripe.id.clone(),
                blinded_ghost_key_base64: blinded_key.to_string(),
                notary_certificate_base64: Some(notary.certificate.to_base64().unwrap()),
            };
            let client = self.client.clone();
            let dir = self.notary_dir.path().to_path_buf();
            async move { sign_certificate_with(client, &dir, request).await }
        }
    }

    fn blind_rng() -> impl ghostkey_lib::blind_rsa::reexports::rand::CryptoRng {
        use ghostkey_lib::blind_rsa::reexports::rand::{rngs::StdRng, SeedableRng};
        StdRng::from_seed(rand::random())
    }

    /// The response was lost, so the donor sends the same blinded key again and
    /// gets the same signature. A different key is still refused.
    #[tokio::test]
    async fn a_signed_payment_signs_the_same_key_again_but_no_other() {
        let donation = Donation::paid("pi_sameKeyAgain").await;
        let key = donation.blinded_key();

        let first = donation.sign(&key).await.unwrap();
        let again = donation.sign(&key).await.unwrap();
        assert_eq!(first.blind_signature_base64, again.blind_signature_base64);
        assert_eq!(
            donation.stripe.updates.load(SeqCst),
            1,
            "signing again must not touch the mark"
        );

        let other = donation.sign(&donation.blinded_key()).await;
        assert!(
            matches!(other, Err(CertificateError::CertificateAlreadySigned)),
            "one donation signed two keys: {other:?}"
        );
        donation.sign(&key).await.unwrap();
    }

    /// Stripe applied the mark but its answer was an error.
    #[tokio::test]
    async fn a_mark_that_applied_but_reported_an_error_can_be_retried() {
        let donation = Donation::paid("pi_updateError").await;
        let key = donation.blinded_key();

        donation.stripe.fail_updates.store(true, SeqCst);
        let failed = donation.sign(&key).await;
        assert!(matches!(failed, Err(CertificateError::StripeError(_))));
        assert!(donation.stripe.mark().is_some());

        donation.stripe.fail_updates.store(false, SeqCst);
        let other = donation.sign(&donation.blinded_key()).await;
        assert!(matches!(
            other,
            Err(CertificateError::CertificateAlreadySigned)
        ));
        donation.sign(&key).await.unwrap();
    }

    /// Payments signed before the mark recorded the key say only "true", so
    /// there is no telling which key they were spent on.
    #[tokio::test]
    async fn a_mark_without_a_key_is_never_signed_again() {
        let donation = Donation::paid("pi_oldMark").await;
        donation
            .stripe
            .metadata
            .lock()
            .unwrap()
            .insert("certificate_signed".to_string(), "true".to_string());

        let result = donation.sign(&donation.blinded_key()).await;
        assert!(matches!(
            result,
            Err(CertificateError::CertificateAlreadySigned)
        ));
    }

    /// A key that cannot be signed (here, longer than the modulus) leaves the
    /// donation unspent.
    #[tokio::test]
    async fn a_failed_signing_leaves_the_mark_alone() {
        let donation = Donation::paid("pi_unsignable").await;
        let unsignable = BlindedMessage(vec![0xff; 4096]).to_base64().unwrap();

        assert!(donation.sign(&unsignable).await.is_err());
        assert_eq!(donation.stripe.updates.load(SeqCst), 0);

        donation.sign(&donation.blinded_key()).await.unwrap();
        let mark = donation.stripe.mark();
        assert!(mark.is_some());
        assert!(donation.sign(&unsignable).await.is_err());
        assert_eq!(donation.stripe.mark(), mark);
    }

    /// The success page throws its key away on a notary mismatch, so that
    /// answer must never be given for a donation already spent on the key.
    #[tokio::test]
    async fn notary_mismatch_is_only_reported_for_an_unspent_donation() {
        let donation = Donation::paid("pi_mismatch").await;
        let key = donation.blinded_key();
        let other = notary("other");

        let unspent = donation.sign_against(&key, &other).await;
        assert!(matches!(unspent, Err(CertificateError::NotaryMismatch)));
        assert_eq!(donation.stripe.mark(), None);

        donation.sign(&key).await.unwrap();
        let spent = donation.sign_against(&key, &other).await;
        assert!(matches!(
            spent,
            Err(CertificateError::CertificateAlreadySigned)
        ));
    }

    /// axum drops the handler when the client disconnects. If that dropped the
    /// claim while Stripe was still applying the mark, a second request could
    /// see the payment unmarked and sign another key, and the late mark would
    /// then let the first key be signed as well.
    #[tokio::test]
    async fn a_disconnect_while_marking_keeps_the_claim_until_the_mark_is_set() {
        let donation = Donation::paid("pi_disconnect").await;
        let key = donation.blinded_key();

        donation.stripe.hold_updates.store(true, SeqCst);
        let request = tokio::spawn(donation.sign(&key));
        donation.stripe.marking().await;
        request.abort();
        assert!(request.await.unwrap_err().is_cancelled());
        donation.stripe.hold_updates.store(false, SeqCst);

        let mut other = tokio::spawn(donation.sign(&donation.blinded_key()));
        let early = tokio::time::timeout(Duration::from_millis(500), &mut other).await;
        assert!(early.is_err(), "signed during another mark: {early:?}");

        donation.stripe.release_update.notify_one();
        let other = other.await.unwrap();
        assert!(matches!(
            other,
            Err(CertificateError::CertificateAlreadySigned)
        ));
        donation.sign(&key).await.unwrap();
    }

    /// Stripe never answers. The donor must not wait for that for ever, and
    /// can still get the key afterwards.
    #[tokio::test]
    async fn a_mark_that_is_never_answered_times_out() {
        let donation = Donation::paid("pi_noAnswer").await;
        let key = donation.blinded_key();

        donation.stripe.hold_updates.store(true, SeqCst);
        let request = tokio::spawn(donation.sign(&key));
        donation.stripe.marking().await;
        tokio::time::pause();
        tokio::time::advance(MARK_TIMEOUT).await;
        tokio::time::resume();
        let result = tokio::time::timeout(Duration::from_secs(30), request)
            .await
            .expect("still waiting for Stripe")
            .unwrap();
        assert!(matches!(
            result,
            Err(CertificateError::StripeError(stripe::StripeError::Timeout))
        ));

        donation.stripe.hold_updates.store(false, SeqCst);
        donation.sign(&key).await.unwrap();
    }
}
