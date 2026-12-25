# Wolide Release & Maintenance Runbook

**Wolide** is Wolinet Technology's sovereign, GPU-accelerated AI code editor, following the **Wolinet Unified Topology** ([`wolide-architecture.md`](./wolide-architecture.md)):
- **Identity & SSO:** **WolID** (`https://id.wolinet.com`) — OIDC PKCE (Client ID `405277968252921729`, no manual API key prompts)
- **AI Gateway & Quotas:** **Lango** (`https://lango.wolinet.com/v1`) — dynamic model catalog, usage, pricing, skills, agents, Wolinet Deep Search (WDS), and MCP
- **Billing & Plans:** **WolinetPesa** (`https://wolinetpesa.wolinet.com`)

## Git Repository
- `origin` → `https://github.com/wolinet-renatus/wolide.git` *(private)*

Wolide is independently maintained and released by Wolinet Technology with no upstream sync dependency.

## Lango Gateway & WolID Auth Integration
- Provider module: `crates/language_models/src/provider/wolinet.rs` + `lango_chat.rs`
- Only `WolinetLanguageModelProvider` is registered in `crates/language_models/src/language_models.rs`.
- Model catalog: **zero hardcoded model lists** — all active models, usage limits, pricing, and access are loaded dynamically from `GET https://lango.wolinet.com/v1/models`.
- Auth: **WolID OIDC PKCE** (`https://id.wolinet.com`, loopback callback `http://127.0.0.1:<port>/auth/callback`) + OS keychain storage + `WOLINET_API_KEY` env var for headless/CI.
- Extensions: Third-party extensions are ignored in Git and staged locally in `extensions/` for curation into the **Wolide Marketplace** (hosted & monitored by Wolinet).

## Branding Assets
Regenerate all Wolide logos, macOS/Windows icons, and favicons from the official Wolinet AI logo:
```bash
python3 scripts/generate_wolide_brand_assets.py
```

## Cloudflare R2 Releases
- Binary name: `wolide` (`crates/zed/Cargo.toml`)
- Bucket: `wolinetai` (base URL `https://releases.wolinet.com/wolide`)
- Channels: `stable`, `preview`, `nightly`
- macOS packager: `scripts/package-wolide-mac.sh`
- Upload script: `scripts/publish-wolide-r2.sh`
- CI workflow: `.github/workflows/wolide-release.yml` (triggered by `wolide-v*` tags)
