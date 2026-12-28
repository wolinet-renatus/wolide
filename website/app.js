const MANIFEST_URL = "/api/releases/latest.json";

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
    const tokenRes = await fetch("/api/wolid/exchange", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        code,
        code_verifier: verifier,
        redirect_uri: WOLID_CONFIG.redirectUri,
      }),
    });
    if (!tokenRes.ok) {
      throw new Error(`Token exchange failed: HTTP ${tokenRes.status}`);
    }
    const tokens = await tokenRes.json();
    const profile = tokens.userinfo || {};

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

function detectPlatform() {
  const ua = (navigator.userAgent || "").toLowerCase();
  const platform = (navigator.platform || "").toLowerCase();
  if (ua.includes("win") || platform.includes("win")) return "windows";
  if (ua.includes("linux") && !ua.includes("android")) return "linux";
  if (ua.includes("mac") || platform.includes("mac")) {
    // WebGL renderer hint for Apple Silicon vs Intel
    try {
      const canvas = document.createElement("canvas");
      const gl = canvas.getContext("webgl");
      const dbg = gl && gl.getExtension("WEBGL_debug_renderer_info");
      const renderer = dbg ? String(gl.getParameter(dbg.UNMASKED_RENDERER_WEBGL) || "") : "";
      if (/apple\s*m\d|apple gpu/i.test(renderer)) return "macos-arm64";
    } catch {
      // ignore
    }
    return "macos-x64";
  }
  return "macos-arm64";
}

function shortSha(sha) {
  return typeof sha === "string" && sha.length >= 16 ? `SHA-256: ${sha.slice(0, 16)}…` : "";
}

function versionedUrl(asset, version) {
  if (!asset || !asset.url) return "#downloads";
  const tag =
    typeof asset.sha256 === "string" && asset.sha256.length >= 8
      ? asset.sha256.slice(0, 8)
      : String(version || "");
  if (!tag) return asset.url;
  const sep = asset.url.includes("?") ? "&" : "?";
  return `${asset.url}${sep}v=${encodeURIComponent(tag)}`;
}

async function hydrateReleaseManifest() {
  try {
    const response = await fetch(MANIFEST_URL, { cache: "no-store" });
    if (!response.ok) return;
    const manifest = await response.json();
    const assets = Array.isArray(manifest.assets) ? manifest.assets : [];

    const pill = document.getElementById("release-pill");
    if (pill && manifest.version) {
      pill.textContent = `Wolide v${manifest.version} is now available`;
    }

    const macUniversalAsset = assets.find(
      (a) => a.path && a.path.includes("universal") && a.path.endsWith(".dmg"),
    );
    const macArmAsset = assets.find(
      (a) => a.path && a.path.includes("aarch64") && a.path.endsWith(".dmg"),
    );
    const macIntelAsset = assets.find(
      (a) => a.path && a.path.includes("x86_64") && a.path.endsWith(".dmg"),
    );
    const windowsAsset =
      assets.find((a) => a.path && a.path.includes("Setup") && a.path.endsWith(".exe")) ||
      assets.find((a) => a.path && a.path.endsWith(".msi")) ||
      assets.find((a) => a.path && a.path.toLowerCase().includes("windows") && a.path.endsWith(".exe"));
    const linuxDebAsset = assets.find((a) => a.path && a.path.endsWith(".deb"));
    const linuxTarAsset = assets.find(
      (a) => a.path && a.path.includes("linux") && a.path.endsWith(".tar.gz"),
    );

    function setCardBuilding(badgeId, btnId, metaId, label) {
      const badge = document.getElementById(badgeId);
      const btn = document.getElementById(btnId);
      const meta = document.getElementById(metaId);
      if (badge) {
        badge.textContent = "Building";
        badge.classList.remove("badge-live");
        badge.classList.add("badge-soon");
      }
      if (btn) {
        btn.href = "https://github.com/wolinet-renatus/wolide/actions";
        btn.target = "_blank";
        btn.rel = "noopener noreferrer";
        btn.textContent = label;
        btn.classList.remove("btn-primary");
        btn.classList.add("btn-secondary");
      }
      if (meta) {
        meta.textContent = `v${manifest.version} · Release build in progress`;
      }
    }

    if (macArmAsset) {
      const dl = document.getElementById("dl-macos-arm64");
      const meta = document.getElementById("meta-macos-arm64");
      const sha = document.getElementById("sha-macos-arm64");
      if (dl) dl.href = versionedUrl(macArmAsset, manifest.version);
      if (meta) meta.textContent = `v${manifest.version} · Apple Silicon (M1–M4) · ${formatBytes(macArmAsset.size)}`;
      if (sha && macArmAsset.sha256) sha.textContent = shortSha(macArmAsset.sha256);
    } else {
      setCardBuilding("badge-macos-arm64", "dl-macos-arm64", "meta-macos-arm64", "Build in progress…");
    }

    if (macIntelAsset) {
      const dl = document.getElementById("dl-macos-x64");
      const meta = document.getElementById("meta-macos-x64");
      const sha = document.getElementById("sha-macos-x64");
      if (dl) dl.href = versionedUrl(macIntelAsset, manifest.version);
      if (meta) meta.textContent = `v${manifest.version} · macOS Intel (x86_64) · ${formatBytes(macIntelAsset.size)}`;
      if (sha && macIntelAsset.sha256) sha.textContent = shortSha(macIntelAsset.sha256);
    } else {
      setCardBuilding("badge-macos-x64", "dl-macos-x64", "meta-macos-x64", "Build in progress…");
    }

    if (windowsAsset) {
      const dl = document.getElementById("dl-windows-x64");
      const meta = document.getElementById("meta-windows-x64");
      const sha = document.getElementById("sha-windows-x64");
      const winGuide = document.getElementById("guide-windows-filename");
      if (dl) dl.href = versionedUrl(windowsAsset, manifest.version);
      if (meta) meta.textContent = `v${manifest.version} · Windows 10 & 11 (64-bit) · ${formatBytes(windowsAsset.size)}`;
      if (sha && windowsAsset.sha256) sha.textContent = shortSha(windowsAsset.sha256);
      if (winGuide && windowsAsset.path) winGuide.textContent = windowsAsset.path;
    } else {
      setCardBuilding("badge-windows-x64", "dl-windows-x64", "meta-windows-x64", "Windows Installer Building…");
    }

    if (linuxDebAsset || linuxTarAsset) {
      const dlDeb = document.getElementById("dl-linux-deb");
      const dlTar = document.getElementById("dl-linux-tar");
      const meta = document.getElementById("meta-linux-x64");
      const sha = document.getElementById("sha-linux-x64");
      const primaryLinux = linuxDebAsset || linuxTarAsset;
      if (dlDeb && linuxDebAsset) dlDeb.href = versionedUrl(linuxDebAsset, manifest.version);
      else if (dlDeb) dlDeb.style.display = "none";
      if (dlTar && linuxTarAsset) dlTar.href = versionedUrl(linuxTarAsset, manifest.version);
      else if (dlTar) dlTar.style.display = "none";
      if (meta) meta.textContent = `v${manifest.version} · Linux x64 (${formatBytes(primaryLinux.size)})`;
      if (sha && primaryLinux.sha256) sha.textContent = shortSha(primaryLinux.sha256);
    } else {
      setCardBuilding("badge-linux-x64", "dl-linux-deb", "meta-linux-x64", "Linux Package Building…");
      const dlTar = document.getElementById("dl-linux-tar");
      if (dlTar) dlTar.style.display = "none";
    }

    // Auto-select best primary hero download button for the visitor's OS
    const detected = detectPlatform();
    const primaryBtn = document.getElementById("primary-download-btn");
    const primaryLabel = document.getElementById("primary-download-label");
    const heroChoice =
      detected === "windows" && windowsAsset
        ? { asset: windowsAsset, label: `Download v${manifest.version} for Windows (x64)` }
        : detected === "linux" && (linuxDebAsset || linuxTarAsset)
          ? { asset: linuxDebAsset || linuxTarAsset, label: `Download v${manifest.version} for Linux (x64)` }
          : macUniversalAsset
            ? { asset: macUniversalAsset, label: `Download v${manifest.version} for macOS (Universal)` }
            : detected === "macos-arm64" && macArmAsset
              ? { asset: macArmAsset, label: `Download v${manifest.version} for macOS (Apple Silicon)` }
              : macIntelAsset
                ? { asset: macIntelAsset, label: `Download v${manifest.version} for macOS (Intel)` }
                : macArmAsset
                  ? { asset: macArmAsset, label: `Download v${manifest.version} for macOS` }
                  : null;
    if (heroChoice && primaryBtn && primaryLabel) {
      primaryBtn.href = versionedUrl(heroChoice.asset, manifest.version);
      primaryLabel.textContent = heroChoice.label;
    }
  } catch {
    // Keep static download links intact if manifest cannot be fetched.
  }
}

renderAuthState(getStoredSession());
handleWolidCallbackIfPresent();
hydrateReleaseManifest();
