const MANIFEST_URL = "https://releases.wolinet.com/wolide/stable/latest.json";

// Wolid Sovereign Identity Platform (OIDC + OAuth 2.0 Authorization Code + PKCE)
const WOLID_ISSUER = "https://id.wolinet.com";
const WOLID_CONFIG = {
  issuer: WOLID_ISSUER,
  authorizationEndpoint: `${WOLID_ISSUER}/oauth/v2/authorize`,
  tokenEndpoint: `${WOLID_ISSUER}/oauth/v2/token`,
  userinfoEndpoint: `${WOLID_ISSUER}/oidc/v1/userinfo`,
  endSessionEndpoint: `${WOLID_ISSUER}/oidc/v1/end_session`,
  // Set your public SPA Client ID created in https://id.wolinet.com/ui/console/
  clientId: window.WOLID_CLIENT_ID || "405277968252921729",
  redirectUri: `${window.location.origin}/auth/callback`,
  postLogoutRedirectUri: `${window.location.origin}/`,
  scopes: "openid profile email offline_access",
};

const STORAGE_SESSION = "wolide_wolid_session";
const STORAGE_VERIFIER = "wolide_pkce_verifier";
const STORAGE_STATE = "wolide_pkce_state";

function formatBytes(bytes) {
  if (!Number.isFinite(bytes) || bytes <= 0) return "";
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function base64UrlEncode(buffer) {
  const bytes = new Uint8Array(buffer);
  let binary = "";
  for (let i = 0; i < bytes.byteLength; i += 1) {
    binary += String.fromCharCode(bytes[i]);
  }
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/g, "");
}

function randomToken(length = 32) {
  const bytes = new Uint8Array(length);
  crypto.getRandomValues(bytes);
  return base64UrlEncode(bytes.buffer);
}

async function createCodeChallenge(verifier) {
  const data = new TextEncoder().encode(verifier);
  const digest = await crypto.subtle.digest("SHA-256", data);
  return base64UrlEncode(digest);
}

function getStoredSession() {
  try {
    const raw = localStorage.getItem(STORAGE_SESSION);
    if (!raw) return null;
    const session = JSON.parse(raw);
    if (session.expiresAt && Date.now() > session.expiresAt) {
      localStorage.removeItem(STORAGE_SESSION);
      return null;
    }
    return session;
  } catch {
    return null;
  }
}

async function startWolidLogin() {
  const verifier = randomToken(32);
  const state = randomToken(16);
  const challenge = await createCodeChallenge(verifier);

  sessionStorage.setItem(STORAGE_VERIFIER, verifier);
  sessionStorage.setItem(STORAGE_STATE, state);

  const params = new URLSearchParams({
    client_id: WOLID_CONFIG.clientId,
    redirect_uri: WOLID_CONFIG.redirectUri,
    response_type: "code",
    scope: WOLID_CONFIG.scopes,
    code_challenge: challenge,
    code_challenge_method: "S256",
    state,
  });

  window.location.href = `${WOLID_CONFIG.authorizationEndpoint}?${params.toString()}`;
}

function signOutWolid() {
  const session = getStoredSession();
  localStorage.removeItem(STORAGE_SESSION);
  renderAuthState(null);

  if (session && session.idToken) {
    const params = new URLSearchParams({
      id_token_hint: session.idToken,
      post_logout_redirect_uri: WOLID_CONFIG.postLogoutRedirectUri,
    });
    window.location.href = `${WOLID_CONFIG.endSessionEndpoint}?${params.toString()}`;
  }
}

async function handleWolidCallbackIfPresent() {
  const url = new URL(window.location.href);
  const code = url.searchParams.get("code");
  const state = url.searchParams.get("state");
  const error = url.searchParams.get("error");

  if (error) {
    console.warn("Wolid sign-in error:", error, url.searchParams.get("error_description"));
    url.searchParams.delete("error");
    url.searchParams.delete("error_description");
    url.searchParams.delete("state");
    window.history.replaceState({}, document.title, url.pathname + url.search);
    return;
  }

  if (!code || !state) return;

  const expectedState = sessionStorage.getItem(STORAGE_STATE);
  const verifier = sessionStorage.getItem(STORAGE_VERIFIER);
  sessionStorage.removeItem(STORAGE_STATE);
  sessionStorage.removeItem(STORAGE_VERIFIER);

  url.searchParams.delete("code");
  url.searchParams.delete("state");
  const cleanPath = url.pathname === "/auth/callback" ? "/" : url.pathname;
  window.history.replaceState({}, document.title, cleanPath + url.search);

  if (!expectedState || state !== expectedState || !verifier) {
    console.warn("Wolid OIDC state mismatch; ignoring callback.");
    return;
  }

  try {
    const body = new URLSearchParams({
      grant_type: "authorization_code",
      client_id: WOLID_CONFIG.clientId,
      code,
      redirect_uri: WOLID_CONFIG.redirectUri,
      code_verifier: verifier,
    });

    const tokenRes = await fetch(WOLID_CONFIG.tokenEndpoint, {
      method: "POST",
      headers: { "Content-Type": "application/x-www-form-urlencoded" },
      body: body.toString(),
    });
    if (!tokenRes.ok) {
      throw new Error(`Token exchange failed: HTTP ${tokenRes.status}`);
    }
    const tokens = await tokenRes.json();

    let profile = {};
    if (tokens.access_token) {
      const userRes = await fetch(WOLID_CONFIG.userinfoEndpoint, {
        headers: { Authorization: `Bearer ${tokens.access_token}` },
      });
      if (userRes.ok) {
        profile = await userRes.json();
      }
    }

    const session = {
      accessToken: tokens.access_token,
      idToken: tokens.id_token,
      expiresAt: Date.now() + (Number(tokens.expires_in) || 3600) * 1000,
      sub: profile.sub || "",
      wusrId: profile.wusr_id || (profile.sub ? `wol_u_${profile.sub}` : ""),
      email: profile.email || "",
      name: profile.name || profile.preferred_username || profile.email || "Wolinet User",
    };
    localStorage.setItem(STORAGE_SESSION, JSON.stringify(session));
    renderAuthState(session);
  } catch (err) {
    console.error("Wolid auth callback error:", err);
  }
}

function renderAuthState(session) {
  const btn = document.getElementById("wolid-signin-btn");
  if (!btn) return;

  if (session && (session.name || session.email)) {
    const label = session.email || session.name;
    btn.textContent = `${label} · Sign out`;
    btn.title = "Signed in with Wolinet ID (click to sign out)";
    btn.onclick = signOutWolid;
  } else {
    btn.textContent = "Sign in with Wolinet";
    btn.title = "Sign in with your Wolinet ID";
    btn.onclick = startWolidLogin;
  }
}

async function hydrateReleaseManifest() {
  try {
    const response = await fetch(MANIFEST_URL, { cache: "no-store" });
    if (!response.ok) return;
    const manifest = await response.json();

    const pill = document.getElementById("release-pill");
    if (pill && manifest.version) {
      pill.textContent = `Wolide v${manifest.version} is now available`;
    }

    const macIntelAsset = (manifest.assets || []).find(
      (asset) => asset.path && asset.path.includes("x86_64") && asset.path.endsWith(".dmg")
    );
    if (macIntelAsset) {
      const sizeText = formatBytes(macIntelAsset.size);
      const primaryBtn = document.getElementById("primary-download-btn");
      const dlBtn = document.getElementById("dl-macos-x64");
      const meta = document.getElementById("meta-macos-x64");

      if (primaryBtn) primaryBtn.href = macIntelAsset.url;
      if (dlBtn) dlBtn.href = macIntelAsset.url;
      if (meta && sizeText) {
        meta.textContent = `v${manifest.version} · macOS 12 or later · ${sizeText}`;
      }
    }

    const windowsAsset = (manifest.assets || []).find(
      (asset) => asset.path && asset.path.includes("windows") && asset.path.endsWith(".exe")
    );
    if (windowsAsset) {
      const sizeText = formatBytes(windowsAsset.size);
      const winBtn = document.getElementById("dl-windows-x64");
      const winMeta = document.getElementById("meta-windows-x64");
      if (winBtn) winBtn.href = windowsAsset.url;
      if (winMeta && sizeText) {
        winMeta.textContent = `v${manifest.version} · Windows 10 & 11 (64-bit) · ${sizeText}`;
      }
    }
  } catch {
    // Keep static download links intact if manifest cannot be fetched.
  }
}

renderAuthState(getStoredSession());
handleWolidCallbackIfPresent();
hydrateReleaseManifest();
