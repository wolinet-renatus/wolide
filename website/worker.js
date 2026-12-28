const WOLID_ISSUER = "https://id.wolinet.com";
const WOLID_CLIENT_ID = "405277968252921729";
const LANGO_BASE_URL = "https://lango.wolinet.com";
const WOLINEX_BASE_URL = "https://wolinex.wolinet.com";
const FREE_TIER_MODELS = [
  "Wolinet Pro Tier",
  "Wolinet Kaka Code",
  "Wolinet Pro Image",
  "Wolinet Pro Vision",
  "Wolinet Sauti",
  "Wolinet Sauti Transcribe",
];
const ALLOWED_REDIRECT_URIS = new Set([
  "https://wolide.wolinet.com/auth/callback",
]);

function hasPrivilegedWolidRole(userinfo) {
  const roles = userinfo?.["urn:zitadel:iam:org:project:roles"];
  if (!roles || typeof roles !== "object") return false;
  return Object.keys(roles).some((r) => {
    const lower = r.toLowerCase();
    return lower === "pro" || lower === "admin" || lower === "iam_owner" || lower === "org_owner";
  });
}

async function fetchWolinexAccountKey(tokens) {
  if (!tokens?.id_token) {
    return { key: null, note: "missing id_token" };
  }
  try {
    const res = await fetch(`${WOLINEX_BASE_URL}/api/wolinet/auth/session`, {
      method: "GET",
      headers: {
        Authorization: `Bearer ${tokens.id_token}`,
        "User-Agent": "Wolide-Auth-Bridge/1.0",
      },
    });
    if (!res.ok) {
      return { key: null, note: `wolinex HTTP ${res.status}` };
    }
    const data = await res.json().catch(() => null);
    if (
      data?.authenticated &&
      typeof data?.api_key === "string" &&
      data.api_key.trim().startsWith("sk-")
    ) {
      return { key: data.api_key.trim(), note: "wolinex-session" };
    }
    return {
      key: null,
      note: `wolinex authenticated=${Boolean(data?.authenticated)} has_key=${Boolean(data?.api_key)}`,
    };
  } catch (err) {
    return { key: null, note: `wolinex error: ${String(err).slice(0, 120)}` };
  }
}

async function provisionLangoVirtualKey(tokens, userinfo, env) {
  if (!userinfo?.sub) {
    return { key: null, error: "WolID userinfo missing sub" };
  }

  // 1. Primary: sync the user's unified Wolinet virtual API key from wolinex.wolinet.com
  // using the verified WolID id_token (preserves existing PRO/admin tier, credits & history).
  const wolinexAttempt = await fetchWolinexAccountKey(tokens);
  if (wolinexAttempt.key) {
    return { key: wolinexAttempt.key, error: null };
  }

  // 2. Fallback: mint a scoped Lango virtual API key directly on lango.wolinet.com
  // for brand-new WolID accounts that have not visited wolinex yet.
  const masterKey = typeof env.LANGO_MASTER_KEY === "string" ? env.LANGO_MASTER_KEY.trim() : "";
  if (!masterKey) {
    return {
      key: null,
      error: `${wolinexAttempt.note}; LANGO_MASTER_KEY secret not set on Worker`,
    };
  }

  const wuid =
    typeof userinfo.wusr_id === "string" && userinfo.wusr_id.trim()
      ? userinfo.wusr_id.trim()
      : `wol_u_${userinfo.sub}`;
  const email = typeof userinfo.email === "string" ? userinfo.email.trim() : undefined;
  const headers = {
    "Content-Type": "application/json",
    "User-Agent": "Wolide-Auth-Bridge/1.0",
    Authorization: `Bearer ${masterKey}`,
  };

  const isPrivileged = hasPrivilegedWolidRole(userinfo);
  const keyPayload = {
    user_id: wuid,
    key_alias: `wolide-${wuid}-${Date.now()}`,
    duration: "30d",
    metadata: { source: "wolide-desktop", email: email || "" },
  };
  if (!isPrivileged) {
    keyPayload.models = FREE_TIER_MODELS;
    keyPayload.max_budget = 0.01;
  }

  const keyRes = await fetch(`${LANGO_BASE_URL}/key/generate`, {
    method: "POST",
    headers,
    body: JSON.stringify(keyPayload),
  });
  if (keyRes.ok) {
    const keyJson = await keyRes.json().catch(() => null);
    if (typeof keyJson?.key === "string" && keyJson.key.trim()) {
      return { key: keyJson.key.trim(), error: null };
    }
  }
  const errBody = await keyRes.text().catch(() => "");

  // Minimal fallback payload matching gateway-auth GenerateKeyRequest
  const retryRes = await fetch(`${LANGO_BASE_URL}/key/generate`, {
    method: "POST",
    headers,
    body: JSON.stringify({
      user_id: wuid,
      key_alias: `wolide-${wuid}-${Date.now()}`,
    }),
  });
  if (retryRes.ok) {
    const retryJson = await retryRes.json().catch(() => null);
    if (typeof retryJson?.key === "string" && retryJson.key.trim()) {
      return { key: retryJson.key.trim(), error: null };
    }
  }
  const retryErr = await retryRes.text().catch(() => "");

  return {
    key: null,
    error: `${wolinexAttempt.note} | Lango /key/generate HTTP ${keyRes.status}: ${errBody.slice(0, 180)} | retry HTTP ${retryRes.status}: ${retryErr.slice(0, 180)}`,
  };
}

function escapeHtml(value) {
  return String(value ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

function parseDesktopPort(state) {
  if (!state || !state.startsWith("desktop:")) return null;
  const parts = state.split(":");
  if (parts.length < 3) return null;
  const port = Number.parseInt(parts[1], 10);
  if (!Number.isInteger(port) || port < 1024 || port > 65535) return null;
  return port;
}

function renderDesktopBridgePage({ loopbackUrl, errorMessage }) {
  const safeUrl = loopbackUrl ? escapeHtml(loopbackUrl) : "";
  const isError = Boolean(errorMessage);
  const title = isError ? "WolID Sign-In Error" : "Returning to Wolide";
  const subtitle = isError
    ? escapeHtml(errorMessage)
    : "Authentication succeeded. Redirecting back to the Wolide desktop app…";

  return `<!doctype html>
<html lang="en">
  <head>
    <meta charset="UTF-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1.0" />
    <title>${title} — Wolide</title>
    <link rel="icon" type="image/svg+xml" href="/assets/favicon.svg" />
    <link rel="stylesheet" href="/styles.css" />
    ${!isError && safeUrl ? `<meta http-equiv="refresh" content="0;url=${safeUrl}" />` : ""}
  </head>
  <body>
    <div class="ambient-glow ambient-glow-left" aria-hidden="true"></div>
    <div class="ambient-glow ambient-glow-right" aria-hidden="true"></div>
    <main style="min-height:100vh;display:flex;align-items:center;justify-content:center;padding:24px;">
      <section style="width:100%;max-width:460px;background:rgba(14,19,32,0.92);border:1px solid rgba(148,163,184,0.18);border-radius:18px;padding:36px 32px;text-align:center;box-shadow:0 24px 60px rgba(0,0,0,0.45);">
        <div style="display:inline-flex;align-items:center;gap:10px;margin-bottom:20px;">
          <img src="/assets/wolide-mark.svg" alt="" width="34" height="34" />
          <span class="brand-wordmark">Wolide</span>
        </div>
        <h1 style="font-size:1.5rem;margin:0 0 10px;">${title}</h1>
        <p class="hero-subtitle" style="margin:0 0 24px;font-size:0.95rem;">${subtitle}</p>
        ${
          !isError && safeUrl
            ? `<a class="btn btn-primary btn-lg" href="${safeUrl}" style="width:100%;justify-content:center;">Open Wolide</a>
               <p class="hero-meta" style="margin-top:14px;">If Wolide did not open automatically, click the button above.</p>
               <script>window.location.replace(${JSON.stringify(loopbackUrl)});</script>`
            : `<a class="btn btn-secondary" href="/">Back to Wolide</a>`
        }
      </section>
    </main>
  </body>
</html>`;
}

async function handleTokenExchange(request, env) {
  let payload;
  try {
    payload = await request.json();
  } catch {
    return Response.json({ error: "invalid_json" }, { status: 400 });
  }

  const code = typeof payload?.code === "string" ? payload.code.trim() : "";
  const codeVerifier =
    typeof payload?.code_verifier === "string" ? payload.code_verifier.trim() : "";
  const redirectUri =
    typeof payload?.redirect_uri === "string"
      ? payload.redirect_uri.trim()
      : "https://wolide.wolinet.com/auth/callback";

  if (!code || !codeVerifier || !ALLOWED_REDIRECT_URIS.has(redirectUri)) {
    return Response.json(
      { error: "invalid_request", error_description: "Missing code, verifier, or invalid redirect_uri" },
      { status: 400 },
    );
  }

  const clientSecret = env.WOLID_CLIENT_SECRET;
  if (!clientSecret) {
    return Response.json(
      { error: "server_misconfigured", error_description: "WOLID_CLIENT_SECRET is not configured on Worker" },
      { status: 500 },
    );
  }

  const form = new URLSearchParams({
    grant_type: "authorization_code",
    client_id: env.WOLID_CLIENT_ID || WOLID_CLIENT_ID,
    client_secret: clientSecret,
    code,
    redirect_uri: redirectUri,
    code_verifier: codeVerifier,
  });

  const tokenRes = await fetch(`${WOLID_ISSUER}/oauth/v2/token`, {
    method: "POST",
    headers: { "Content-Type": "application/x-www-form-urlencoded" },
    body: form.toString(),
  });
  const tokenText = await tokenRes.text();
  if (!tokenRes.ok) {
    return new Response(tokenText, {
      status: tokenRes.status,
      headers: { "Content-Type": "application/json" },
    });
  }

  const tokens = JSON.parse(tokenText);
  let userinfo = null;
  if (tokens.access_token) {
    const uiRes = await fetch(`${WOLID_ISSUER}/oidc/v1/userinfo`, {
      headers: { Authorization: `Bearer ${tokens.access_token}` },
    });
    if (uiRes.ok) {
      userinfo = await uiRes.json();
    }
  }

  const provision = await provisionLangoVirtualKey(tokens, userinfo, env);

  return Response.json(
    {
      access_token: tokens.access_token,
      id_token: tokens.id_token,
      expires_in: tokens.expires_in,
      token_type: tokens.token_type,
      lango_api_key: provision.key,
      lango_provision_error: provision.error,
      userinfo,
    },
    { headers: { "Cache-Control": "no-store" } },
  );
}

let cachedExtensionsCatalog = null;

async function loadExtensionsCatalog(env, origin) {
  if (cachedExtensionsCatalog) {
    return cachedExtensionsCatalog;
  }
  const assetRes = await env.ASSETS.fetch(new Request(new URL("/extensions-catalog.json", origin)));
  if (!assetRes.ok) {
    return [];
  }
  const parsed = await assetRes.json().catch(() => null);
  const data = Array.isArray(parsed?.data) ? parsed.data : [];
  cachedExtensionsCatalog = data;
  return data;
}

async function handleExtensionsApi(request, env, url) {
  const path = url.pathname.replace(/^\/api\/extensions\/?/, "");
  const segments = path ? path.split("/").filter(Boolean) : [];
  const catalog = await loadExtensionsCatalog(env, url.origin);

  // GET /api/extensions
  if (segments.length === 0) {
    const filter = (url.searchParams.get("filter") || "").trim().toLowerCase();
    const providesParam = (url.searchParams.get("provides") || "").trim().toLowerCase();
    const providesFilter = providesParam
      ? providesParam.split(",").map((p) => p.trim()).filter(Boolean)
      : [];

    let items = catalog;
    if (providesFilter.length > 0) {
      items = items.filter((ext) => {
        const prov = Array.isArray(ext.provides) ? ext.provides : [];
        return providesFilter.some((req) => prov.includes(req));
      });
    }
    if (filter) {
      items = items.filter((ext) => {
        const id = (ext.id || "").toLowerCase();
        const name = (ext.name || "").toLowerCase();
        const desc = (ext.description || "").toLowerCase();
        return id.includes(filter) || name.includes(filter) || desc.includes(filter);
      });
    }

    return Response.json(
      { data: items.slice(0, 250) },
      { headers: { "Cache-Control": "public, max-age=300" } },
    );
  }

  // GET /api/extensions/updates?ids=a,b,c
  if (segments.length === 1 && segments[0] === "updates") {
    const idsParam = (url.searchParams.get("ids") || "").trim();
    const ids = new Set(idsParam ? idsParam.split(",").map((s) => s.trim()).filter(Boolean) : []);
    const items = ids.size > 0 ? catalog.filter((ext) => ids.has(ext.id)) : [];
    return Response.json(
      { data: items },
      { headers: { "Cache-Control": "public, max-age=300" } },
    );
  }

  // GET /api/extensions/:id/download or /api/extensions/:id/:version/download
  const isLatestDownload = segments.length === 2 && segments[1] === "download";
  const isVersionDownload = segments.length === 3 && segments[2] === "download";
  if (isLatestDownload || isVersionDownload) {
    const extId = decodeURIComponent(segments[0]);
    const version = isVersionDownload ? decodeURIComponent(segments[1]) : null;
    const entry = catalog.find((ext) => ext.id === extId);
    const resolvedVersion = version || entry?.version || "latest";

    // 1. Check Wolinet R2 mirror first
    const r2Url = `https://releases.wolinet.com/wolide/extensions/${encodeURIComponent(extId)}/${encodeURIComponent(resolvedVersion)}/archive.tar.gz`;
    try {
      const r2Res = await fetch(r2Url, { redirect: "follow" });
      if (r2Res.ok) {
        return new Response(r2Res.body, {
          status: 200,
          headers: {
            "Content-Type": "application/gzip",
            "Cache-Control": "public, max-age=3600",
          },
        });
      }
    } catch {
      // Fall through to open extension archive mirror
    }

    // 2. Fallback: stream prebuilt extension archive via edge gateway
    const mirrorPath = version
      ? `https://api.zed.dev/extensions/${encodeURIComponent(extId)}/${encodeURIComponent(version)}/download`
      : `https://api.zed.dev/extensions/${encodeURIComponent(extId)}/download${url.search}`;
    const mirrorRes = await fetch(mirrorPath, {
      redirect: "follow",
      headers: { "User-Agent": "Wolide-Extensions-Registry/1.0" },
    });
    if (mirrorRes.ok) {
      return new Response(mirrorRes.body, {
        status: 200,
        headers: {
          "Content-Type": mirrorRes.headers.get("Content-Type") || "application/gzip",
          "Cache-Control": "public, max-age=3600",
        },
      });
    }
    return Response.json(
      { error: "extension_archive_not_found", id: extId, version: resolvedVersion },
      { status: 404 },
    );
  }

  // GET /api/extensions/:id
  if (segments.length === 1) {
    const extId = decodeURIComponent(segments[0]);
    const entry = catalog.find((ext) => ext.id === extId);
    return Response.json(
      { data: entry ? [entry] : [] },
      { headers: { "Cache-Control": "public, max-age=300" } },
    );
  }

  return Response.json({ error: "not_found" }, { status: 404 });
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);

    if (url.pathname === "/api/releases/latest.json" && request.method === "GET") {
      const upstream = await fetch("https://releases.wolinet.com/wolide/stable/latest.json", {
        cf: { cacheTtl: 0 },
      });
      if (!upstream.ok) {
        return Response.json({ error: "manifest_unavailable" }, { status: 502 });
      }
      const body = await upstream.text();
      return new Response(body, {
        status: 200,
        headers: {
          "Content-Type": "application/json; charset=utf-8",
          "Cache-Control": "no-store",
          "Access-Control-Allow-Origin": "*",
        },
      });
    }

    if (
      (url.pathname === "/api/extensions" || url.pathname.startsWith("/api/extensions/")) &&
      request.method === "GET"
    ) {
      return handleExtensionsApi(request, env, url);
    }

    if (url.pathname === "/api/wolid/exchange" && request.method === "POST") {
      return handleTokenExchange(request, env);
    }

    if (url.pathname === "/auth/callback" && request.method === "GET") {
      const state = url.searchParams.get("state") || "";
      const port = parseDesktopPort(state);
      if (port) {
        const loopback = new URL(`http://127.0.0.1:${port}/auth/callback`);
        for (const key of ["code", "state", "error", "error_description"]) {
          const val = url.searchParams.get(key);
          if (val !== null) loopback.searchParams.set(key, val);
        }
        const error = url.searchParams.get("error");
        const errorDesc = url.searchParams.get("error_description");
        const html = renderDesktopBridgePage({
          loopbackUrl: loopback.toString(),
          errorMessage: error ? `${error}${errorDesc ? `: ${errorDesc}` : ""}` : null,
        });
        return new Response(html, {
          status: 200,
          headers: {
            "Content-Type": "text/html; charset=utf-8",
            "Cache-Control": "no-store",
          },
        });
      }

      // Web SPA sign-in callback: serve index.html so app.js completes the exchange.
      return env.ASSETS.fetch(new Request(new URL("/index.html", url.origin), request));
    }

    return env.ASSETS.fetch(request);
  },
};
