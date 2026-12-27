const WOLID_ISSUER = "https://id.wolinet.com";
const WOLID_CLIENT_ID = "405277968252921729";
const ALLOWED_REDIRECT_URIS = new Set([
  "https://wolide.wolinet.com/auth/callback",
]);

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

  return Response.json(
    {
      access_token: tokens.access_token,
      id_token: tokens.id_token,
      expires_in: tokens.expires_in,
      token_type: tokens.token_type,
      userinfo,
    },
    { headers: { "Cache-Control": "no-store" } },
  );
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);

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
