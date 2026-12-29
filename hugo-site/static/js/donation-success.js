// WebAssembly module
let wasmModule;

// Helper function for base64 encoding (only used by the ?test page)
function bufferToBase64(buffer) {
    return btoa(String.fromCharCode.apply(null, new Uint8Array(buffer)));
}

// Has the user got their Ghost Key somewhere other than this page?
//
// This matters more here than it looks. The key is generated in this browser
// and the server signs exactly one per payment. This tab holds the only copy
// (see pendingKeyName), and closing it without saving loses a donation that
// cannot be reissued. Until this was added, nothing told the user that or got
// in their way.
let ghostKeySaved = false;

function markGhostKeySaved() {
  if (ghostKeySaved) return;
  ghostKeySaved = true;
  const unsaved = document.getElementById('unsavedWarning');
  const saved = document.getElementById('savedConfirmation');
  const importNotice = document.getElementById('importNotice');
  if (unsaved) unsaved.style.display = 'none';
  if (importNotice) importNotice.style.display = 'none';
  if (saved) saved.style.display = 'block';
}

// The import tab opened. That is not proof of a saved key: the vault is
// cross-origin and cannot report back, and with no Freenet peer running the tab
// only shows a connection error. So say what to check, and keep the
// beforeunload guard on until the key is copied or downloaded.
function showImportNotice() {
  if (ghostKeySaved) return;
  const unsaved = document.getElementById('unsavedWarning');
  const importNotice = document.getElementById('importNotice');
  if (unsaved) unsaved.style.display = 'none';
  if (importNotice) importNotice.style.display = 'block';
}

// Browsers only honour this after the user has interacted with the page, and
// they show their own generic wording -- we cannot supply the text. That is
// enough: the point is the confirmation step, not the sentence.
window.addEventListener('beforeunload', (event) => {
  const section = document.getElementById('certificateSection');
  const keyIsOnScreen = section && section.style.display !== 'none';
  if (keyIsOnScreen && !ghostKeySaved) {
    event.preventDefault();
    event.returnValue = '';
    return '';
  }
});

// The text of anything thrown. The wasm module throws plain strings, which have
// no `message`.
function errorText(error) {
  return error && error.message ? error.message : String(error);
}

// Copy the key, reporting whether that worked: true only if the browser said so.
async function copyKey(textarea) {
  textarea.select();
  try {
    await navigator.clipboard.writeText(textarea.value);
    return true;
  } catch (error) {
    console.warn("Clipboard API unavailable, trying execCommand:", error);
  }
  try {
    return document.execCommand('copy');
  } catch (error) {
    console.warn("execCommand copy failed:", error);
    return false;
  }
}

// URL-safe base64 encode a string (for import URLs)
function urlSafeBase64(str) {
    return btoa(str).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

// Load WebAssembly module
async function loadWasmModule() {
    try {
        const wasm = await import('/wasm/gkwasm.js');
        await wasm.default('/wasm/gkwasm_bg.wasm');
        wasmModule = wasm;
        console.log("WebAssembly module loaded");
    } catch (error) {
        console.error("Failed to load WebAssembly module:", error);
        if (error instanceof TypeError && error.message.includes('Failed to fetch')) {
            console.error("This might be due to the WASM file not being found or CORS issues.");
        } else if (error instanceof WebAssembly.CompileError) {
            console.error("This might be due to the wrong MIME type being served for the WASM file.");
        }
        throw error;
    }
}

// Function to check for required elements and log detailed information
function checkRequiredElements() {
  const requiredElements = [
    { id: 'certificateSection', selector: 'div#certificateSection' },
    { id: 'certificate-info', selector: 'div#certificate-info' },
    { id: 'errorMessage', selector: 'div#errorMessage' },
    { id: 'combinedKey', selector: 'textarea#combinedKey' }
  ];
  
  console.log("Checking for required elements...");
  
  const missingElements = requiredElements.filter(el => {
    const element = document.querySelector(el.selector);
    if (!element) {
      console.error(`Element not found: ${el.id} (selector: ${el.selector})`);
    } else {
      console.log(`Element found: ${el.id}`);
    }
    return !element;
  });
  
  if (missingElements.length > 0) {
    console.error("Missing required elements:", missingElements.map(el => el.id));
    const errorMessage = `Warning: Some elements are missing. The page may not function correctly. ` +
                         `Missing elements: ${missingElements.map(el => el.id).join(', ')}. `;
    showError(errorMessage);
    // Return true to allow the script to continue
    return true;
  }
  console.log("All required elements found.");
  return true;
}

// Function to initialize the page
async function initPage() {
  console.log("Initializing page");
  
  // Check if we're on the correct page
  if (!document.querySelector('#certificateSection')) {
    console.log("Not on the donation success page, script will not run.");
    return;
  }

  console.log("Donation success page detected. Checking required elements...");
  if (!checkRequiredElements()) {
    console.error("Required elements not found. Page initialization failed.");
    return;
  }

  try {
    await loadWasmModule();
  } catch (error) {
    console.error("Failed to load WebAssembly module:", error);
    showError('Failed to load necessary components. Please try again later.');
    return;
  }

  const urlParams = new URLSearchParams(window.location.search);
  const paymentIntent = urlParams.get('payment_intent');
  const isTestMode = urlParams.get('test') !== null;

  console.log("URL parameters:", {
    paymentIntent: paymentIntent || 'Not found',
    isTestMode: isTestMode
  });

  if (isTestMode) {
    console.log("Test mode detected");
    generateTestCertificate();
  } else if (urlParams.get('redirect_status') === 'failed') {
    // Set by Stripe when the bank refused the payment, e.g. at 3-D Secure.
    showError('Your payment did not go through, so no Ghost Key was created. Please return to the donation page and try again.');
  } else if (paymentIntent) {
    console.log("Payment intent detected:", paymentIntent);
    await generateAndSignCertificate(paymentIntent);
  } else {
    console.log("No payment intent or test mode detected");
    showError('Payment information not found.');
  }
}

// Ensure the DOM is fully loaded before running the script
document.addEventListener('DOMContentLoaded', async () => {
  console.log("DOMContentLoaded event fired");
  try {
    await initPage();
  } catch (error) {
    console.error("Error during page initialization:", error);
    showError('An error occurred while initializing the page. Please try again later.');
  }
});

// Log any errors that occur during script execution
window.onerror = function(message, source, lineno, colno, error) {
  console.error("Unhandled error:", { message, source, lineno, colno, error });
  showError('An unexpected error occurred. Please try again later.');
};

function generateTestCertificate() {
  console.log("Generating test certificate");
  const pem = (label, length) =>
    `-----BEGIN ${label}-----\n${bufferToBase64(nacl.randomBytes(length))}\n-----END ${label}-----`;

  displayCertificate(pem('GHOSTKEY_CERTIFICATE_V1', 64), pem('SIGNING_KEY_V1', 32));
  document.getElementById('certificate-info').textContent =
    'Test page: this is random data, not a real Ghost Key.';
}

// The notary certificate this payment was quoted. It must be the one we blind
// against: the server signs with its pair, and notary keys rotate monthly.
// localStorage is only a fallback (an API without this endpoint), because every
// tab shares it and another checkout may have overwritten it with a different
// month's certificate for the same amount.
async function fetchQuotedNotaryCertificate(paymentIntentId) {
  try {
    const apiUrl = window.ghostkeyApiUrl;
    // Bounded, so a hung request falls back instead of leaving the page
    // spinning. AbortController rather than AbortSignal.timeout, which older
    // browsers lack (it would throw and silently skip this fetch every time).
    // The timer covers the body as well as the headers.
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), 20000);
    try {
      const response = await fetch(
        `${apiUrl}/notary-certificate/${encodeURIComponent(paymentIntentId)}`,
        { signal: controller.signal }
      );
      if (!response.ok) {
        console.warn("Could not fetch quoted notary certificate:", response.status);
        return null;
      }
      const data = await response.json();
      return data.notary_certificate_base64 || null;
    } finally {
      clearTimeout(timer);
    }
  } catch (error) {
    console.warn("Could not fetch quoted notary certificate:", error);
    return null;
  }
}

// The certificate the donation form stored in this browser, if any. The legacy
// delegate key is for sessions opened before the rename; its removal is tracked
// in freenet/web#24.
function storedNotaryCertificate() {
  try {
    return (
      localStorage.getItem('notary_certificate_base64') ||
      localStorage.getItem('delegate_certificate_base64')
    );
  } catch (error) {
    console.warn("Browser storage is blocked:", error);
    return null;
  }
}

// The server signs one blinded key per payment, but will sign that same key
// again. So the key pair is stored before it is sent, and reused if the page is
// reloaded: otherwise a response lost on the way here would leave the donor
// with a spent donation and no Ghost Key. The signature is added once it has
// produced a Ghost Key, so that a reload then needs no server. sessionStorage,
// because the private key should not stay on disk once the tab is gone (though a
// browser can bring it back when it reopens a closed tab).
function pendingKeyName(paymentIntentId) {
  return `ghostkey_pending_${paymentIntentId}`;
}

function loadPendingKey(paymentIntentId) {
  try {
    return JSON.parse(sessionStorage.getItem(pendingKeyName(paymentIntentId)));
  } catch (error) {
    console.warn("Could not read the stored key:", error);
    return null;
  }
}

// Returns whether the key was stored. Browsers can block storage; the page then
// still works, but a reload cannot recover the key.
function storePendingKey(paymentIntentId, pendingKey) {
  try {
    sessionStorage.setItem(pendingKeyName(paymentIntentId), JSON.stringify(pendingKey));
    return true;
  } catch (error) {
    console.warn("Could not store the key:", error);
    return false;
  }
}

function discardPendingKey(paymentIntentId) {
  try {
    sessionStorage.removeItem(pendingKeyName(paymentIntentId));
  } catch (error) {
    console.warn("Could not discard the stored key:", error);
  }
}

// Generate a key pair and blind its public key with the notary certificate this
// payment was quoted.
async function createPendingKey(paymentIntentId) {
  const notaryCertificateBase64 =
    (await fetchQuotedNotaryCertificate(paymentIntentId)) || storedNotaryCertificate();
  if (!notaryCertificateBase64) {
    throw new Error('could not load the notary certificate for this payment. Please reload the page to try again.');
  }

  // Generate key pair and blind the public key using WebAssembly
  console.log("Generating key pair and blinding public key");
  const seed = crypto.getRandomValues(new Uint8Array(32));
  const result = wasmModule.wasm_generate_keypair_and_blind(notaryCertificateBase64, seed);

  if (typeof result === 'string') {
    throw new Error(result); // This is an error message
  }
  console.log("Key pair generated and public key blinded");

  return {
    notaryCertificateBase64,
    publicKey: result.ec_verifying_key,
    privateKey: result.ec_signing_key,
    blindingSecret: result.blinding_secret,
    blindedPublicKey: result.blinded_signing_key
  };
}

// Returns the server's signature of the blinded key. `reloadAdvice` is added to
// errors that a reload can recover from.
async function requestSignature(paymentIntentId, pendingKey, reloadAdvice) {
  // Now send the blinded public key to the server for signing
  console.log("Sending blinded public key for signing");
  let signResponse;
  try {
    const apiUrl = window.ghostkeyApiUrl;
    if (!apiUrl) {
      throw new Error('API URL is not set');
    }
    signResponse = await fetch(`${apiUrl}/sign-certificate`, {
      method: 'POST',
      headers: { 
        'Content-Type': 'application/json',
      },
      body: JSON.stringify({
        payment_intent_id: paymentIntentId,
        blinded_ghost_key_base64: pendingKey.blindedPublicKey,
        // Lets the server refuse a mismatch before spending the donation.
        notary_certificate_base64: pendingKey.notaryCertificateBase64
      }),
      credentials: 'same-origin'
    });
  } catch (error) {
    console.error("Network error when sending blinded public key for signing:", error);
    throw new Error(`Network error: ${error.message}.${reloadAdvice}`);
  }

  if (!signResponse.ok) {
    // A connection lost here must not hide the advice below.
    const body = await signResponse.text().catch(() => '');
    console.error("Server error when sending blinded public key for signing:", signResponse.status, body);
    if (signResponse.status === 409 && body.includes('different notary certificate')) {
      // The donation is unspent, and only a new key can be signed. The other
      // 409 means that it is spent, perhaps on this key, so keep the key then.
      discardPendingKey(paymentIntentId);
    }
    let reason;
    try {
      reason = JSON.parse(body).error;
    } catch (error) {
      // Not from the API itself, e.g. a proxy's HTML error page.
    }
    reason = reason || `the server replied with status ${signResponse.status}. Please try again later.`;
    throw new Error(reason + (signResponse.status >= 500 ? reloadAdvice : ''));
  }

  let signData;
  try {
    signData = await signResponse.json();
  } catch (error) {
    throw new Error(`Network error: ${error.message}.${reloadAdvice}`);
  }
  console.log("Received signed blinded public key");

  if (!signData.blind_signature_base64) {
    throw new Error('Invalid signing data received from server');
  }
  return signData.blind_signature_base64;
}

async function generateAndSignCertificate(paymentIntentId) {
  console.log("Starting generateAndSignCertificate");
  try {
    let pendingKey = loadPendingKey(paymentIntentId);
    let stored = pendingKey !== null;
    if (!pendingKey) {
      pendingKey = await createPendingKey(paymentIntentId);
      stored = storePendingKey(paymentIntentId, pendingKey);
    }
    const reloadAdvice = stored
      ? ' Your key is still in this tab. Do not close it; reload this page to try again.'
      : '';
    const blindSignature =
      pendingKey.blindSignature || (await requestSignature(paymentIntentId, pendingKey, reloadAdvice));

    // Generate the Ghostkey certificate using WebAssembly
    console.log("Generating Ghost Key certificate");
    const ghostkeyCertResult = wasmModule.wasm_generate_ghost_key_certificate(
      pendingKey.notaryCertificateBase64,
      blindSignature,
      pendingKey.blindingSecret,
      pendingKey.publicKey,
      pendingKey.privateKey
    );

    console.log("Ghost Key certificate and signing key generated");
    storePendingKey(paymentIntentId, { ...pendingKey, blindSignature });
    displayCertificate(ghostkeyCertResult.armored_ghost_key_cert, ghostkeyCertResult.armored_ghost_key_signing_key);
  } catch (error) {
    console.error("Error in generateAndSignCertificate:", error);
    showError('Error generating certificate: ' + errorText(error));
  }
}

function displayCertificate(armoredCertificate, armoredSigningKey) {
  console.log("Displaying certificate");
  try {
    console.log("Armored certificate and signing key received");

    const certificateSection = document.getElementById('certificateSection');
    const certificateInfo = document.getElementById('certificate-info');
    const combinedKeyTextarea = document.getElementById('combinedKey');
    
    if (!certificateSection || !certificateInfo || !combinedKeyTextarea) {
      console.error("Required elements not found");
      throw new Error("Required elements not found");
    }
    
    certificateSection.style.display = 'block';
    certificateInfo.style.display = 'block';
    
    const combinedOutput = `${armoredCertificate}\n\n${armoredSigningKey}`;
    combinedKeyTextarea.value = combinedOutput;
    console.log("Ghost Key certificate and signing key populated in textarea");

    // Set up copy button
    const copyButton = document.getElementById('copyCombinedKey');
    if (copyButton) {
      copyButton.addEventListener('click', async function() {
        if (!(await copyKey(combinedKeyTextarea))) {
          showError('Could not copy your Ghost Key. Please use Download instead, or select the text in the box and copy it yourself.');
          return;
        }
        clearError();
        copyButton.textContent = 'Copied!';
        setTimeout(() => {
          copyButton.textContent = 'Copy';
        }, 2000);
        markGhostKeySaved();
      });
    }

    // Set up download button
    const downloadButton = document.getElementById('downloadCertificate');
    if (downloadButton) {
      downloadButton.addEventListener('click', function() {
        const blob = new Blob([combinedOutput], { type: 'text/plain' });
        const url = URL.createObjectURL(blob);
        const a = document.createElement('a');
        a.href = url;
        a.download = 'freenet_ghost_key.pem';
        document.body.appendChild(a);
        a.click();
        document.body.removeChild(a);
        URL.revokeObjectURL(url);
        clearError();
        markGhostKeySaved();
      });
    }

    // Set up Import to Freenet button
    const importButton = document.getElementById('importToFreenet');
    if (importButton) {
      importButton.addEventListener('click', function() {
        // URL-safe base64 encode the PEM strings
        const certB64 = urlSafeBase64(armoredCertificate);
        const skB64 = urlSafeBase64(armoredSigningKey);
        const contractId = 'DLog47hEsrtuGT4N5XCeMBG45m4n1aWM89tBZXue2E1N';
        // localhost rather than the literal 127.0.0.1 dates from when the node
        // served its API on the IPv6 loopback only, so Windows refused the
        // IPv4 literal. Nodes serve both since freenet-core#4332; localhost
        // still reaches peers older than that.
        // If the donor arrived from an app, hand the vault the way back so it
        // can offer a one-click return once the key has actually landed.
        // Re-validated here because it has been through a Stripe redirect;
        // the vault validates it again and is the authority.
        const params = new URLSearchParams(window.location.search);
        const returnTo = params.get('return_to');
        const returnPath = params.get('return_path');
        let returnFragment = '';
        if (returnTo && /^[1-9A-HJ-NP-Za-km-z]{32,50}$/.test(returnTo)) {
          returnFragment = `&return_to=${returnTo}`;
          // Encoded, because the route may itself contain a `#` for an SPA
          // route and this whole thing is going into a fragment -- one `#` too
          // many and the vault's parse breaks.
          if (returnPath) {
            returnFragment += `&return_path=${encodeURIComponent(returnPath)}`;
          }
        }
        const importUrl = `http://localhost:7509/v1/contract/web/${contractId}/#import=${certB64}.${skB64}${returnFragment}`;
        if (!window.open(importUrl, '_blank')) {
          showError('Your browser blocked the import window. Allow pop-ups for this page and try again, or download your Ghost Key instead.');
          return;
        }
        clearError();
        showImportNotice();
      });
    }

    // Display certificate info
    if (certificateInfo) {
      certificateInfo.innerHTML = `<p>Your Ghost Key certificate is ready. You can now copy or download it.</p>`;
    }

    console.log("Certificate and signing key displayed successfully");
  } catch (error) {
    console.error("Error in displayCertificate:", error);
    showError(`Error displaying Ghost Key certificate and signing key: ${errorText(error)}. Please contact support.`);
  }
}

// Verification is now handled by the WebAssembly module

// MessagePack library is loaded globally, no need to require it

function showError(message) {
  // Without a key on screen, the info line still says one is being generated.
  const section = document.getElementById('certificateSection');
  const info = document.getElementById('certificate-info');
  if (info && !(section && section.style.display !== 'none')) {
    info.style.display = 'none';
  }

  const errorElement = document.getElementById('errorMessage');
  if (errorElement) {
    errorElement.textContent = message;
    errorElement.style.display = 'block';
    // It sits below the key, which can fill a small screen.
    errorElement.scrollIntoView({ block: 'nearest' });
  } else {
    console.error("Error element not found. Error message:", message);
  }
}

function clearError() {
  const errorElement = document.getElementById('errorMessage');
  if (errorElement) {
    errorElement.textContent = '';
    errorElement.style.display = 'none';
  }
}
