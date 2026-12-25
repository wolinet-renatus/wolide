# Wolide Architecture & Codebase Skeleton

> **Repository:** `/Users/apple/wolide` (`https://github.com/wolinet-renatus/wolide.git`)  
> **Scope:** Sovereign, Lango-only AI code editor built by **Wolinet Technology**  
> **Topology:** `id.wolinet.com` (WolID) · `lango.wolinet.com` (Lango) · `wolinetpesa.wolinet.com` (WolinetPesa) · `docs.wolinet.com` · `dev.wolinet.com` · `wolide.wolinet.com`

---

## 1. Golden Principle: One Owner Per Responsibility

| Service | Owns | Never Owns |
| :--- | :--- | :--- |
| **`id.wolinet.com` (WolID)** | Passwords, GitHub/Google/Microsoft IdPs (`provider + provider_subject`), 2FA, Organizations, Projects, OIDC apps, permanent `sub` & `wusr_...` | Billing, AI keys, chat history |
| **`wolinetpesa.wolinet.com` (WolinetPesa)** | Subscriptions (`free-tier` / `paid-tier`), invoices, mobile money/card payments, prepaid credit balance | User passwords, model routing |
| **`lango.wolinet.com` (Lango)** | Virtual API keys (`sk-...`), token/Neuron budgets, rate limits, model access control, skills & agentic tools | User passwords, login forms |
| **`wolide` (Desktop & Web)** | Editor UX, workspace, calling `lango.wolinet.com/v1` with user's key, OIDC PKCE login via WolID | Local passwords, third-party AI provider keys |

---

## 2. System & Crate Architecture Diagram

```mermaid
flowchart TB
    subgraph Entry["Desktop & CLI Entrypoints"]
        BIN["crates/zed (bin: wolide)<br/>main.rs • zed.rs • app_menus.rs"]
        CLI["crates/cli<br/>wolide CLI launcher"]
        WEB["website/ (wolide.wolinet.com)<br/>index.html • app.js (WolID PKCE)"]
    end

    subgraph CoreUI["GPUI & Workspace Shell"]
        GPUI["gpui (GPU UI Framework)"]
        WS["crates/workspace • crates/title_bar • crates/sidebar"]
        UI["crates/ui • crates/theme • crates/settings_ui"]
        ONB["crates/onboarding • crates/ai_onboarding"]
    end

    subgraph EditorLang["Editor, Languages & Tools"]
        ED["crates/editor • crates/multi_buffer • crates/rope • crates/vim"]
        LANG["crates/language • crates/languages • crates/grammars • crates/lsp"]
        PROJ["crates/project • crates/worktree • crates/fs • crates/git • crates/git_ui"]
        TERM["crates/terminal_view • crates/debugger_ui • crates/search"]
    end

    subgraph AILango["Sovereign AI Layer (Lango-Only)"]
        LM["crates/language_model • crates/language_model_core"]
        LMS["crates/language_models<br/>wolinet.rs + lango_chat.rs"]
        AG["crates/agent • crates/agent_ui • crates/agent_skills"]
        EP["crates/edit_prediction • crates/edit_prediction_ui"]
        MCP["crates/context_server (MCP) • crates/web_search_providers"]
    end

    subgraph ConfigAuth["Settings, Paths & Identity Routing"]
        CFG["crates/settings • crates/settings_content • assets/settings/default.json"]
        PATHS["crates/paths (APP_NAME = Wolide)<br/>crates/release_channel (com.wolinet.wolide)"]
        CRED["crates/credentials_provider • crates/zed_credentials_provider"]
        URLS["crates/client (zed_urls.rs)"]
    end

    subgraph WolinetCloud["Wolinet Ecosystem (External Services)"]
        WOLID["id.wolinet.com (WolID OIDC)<br/>Client ID: 405277968252921729"]
        LANGO["lango.wolinet.com/v1 (Lango)<br/>Models • Chat • Skills • Agents • WDS • MCP"]
        PESA["wolinetpesa.wolinet.com (WolinetPesa)<br/>Plans • Billing • Credits"]
        R2["releases.wolinet.com/wolide (R2)<br/>Binaries & latest.json"]
    end

    BIN --> CoreUI
    BIN --> EditorLang
    BIN --> AILango
    BIN --> ConfigAuth

    AG --> LM --> LMS
    EP --> LM
    LMS -->|"Bearer sk-... (WOLINET_API_KEY)"| LANGO
    LMS -->|"Keychain / Env"| CRED

    WEB -->|"OIDC PKCE (/auth/callback)"| WOLID
    LMS -->|"Native OIDC PKCE (127.0.0.1 callback)"| WOLID
    WEB -->|"Manifest & Downloads"| R2
    URLS -->|"account_url"| WOLID
    URLS -->|"start_trial / upgrade"| PESA
    URLS -->|"build_api_url"| LANGO
```

---

## 3. Repository Folder Skeleton

```text
/Users/apple/wolide/
├── Cargo.toml / Cargo.lock          # Workspace manifest (211 crates, zero 3rd-party AI deps)
├── README.md                        # Wolide overview & build instructions
├── WOLIDE_RELEASES.md               # R2 release channels & maintenance runbook
├── WOLINET_LICENSE                  # Wolide branding, Lango integration & release license
├── wolide-architecture.md           # This architecture & skeleton reference
│
├── .github/workflows/
│   └── wolide-release.yml           # CI build (macOS x64/arm64, Win x64, Linux x64) → R2
│
├── scripts/                         # Wolide build & release tooling
│   ├── generate_wolide_brand_assets.py
│   ├── package-wolide-mac.sh        # Packages Wolide.app + DMG + latest.json
│   ├── publish-wolide-r2.sh         # Uploads binaries & manifests to Cloudflare R2
│   └── vendor-wolide-deps.sh
│
├── website/                         # wolide.wolinet.com (Cloudflare Workers static site)
│   ├── index.html, styles.css
│   ├── app.js                       # WolID OIDC PKCE (clientId: 405277968252921729) + R2 manifest
│   └── wrangler.jsonc
│
├── assets/
│   ├── branding/wolide/             # Wolide.icns, SVGs, favicons, brand-colors.json
│   ├── icons/ & fonts/ & themes/
│   └── settings/default.json        # Default config (server_url: https://wolide.wolinet.com)
│
├── crates/                          # 211 Rust crates
│   ├── zed/                         # Main desktop binary (`wolide`)
│   │   ├── Cargo.toml               # [[bin]] name = "wolide", default-run = "wolide"
│   │   ├── src/main.rs              # Startup, CLI/GUI boot, APP_NAME_LOWERCASE check
│   │   ├── src/zed.rs               # Window/workspace init, menus, status bar
│   │   └── resources/               # .desktop, Windows .iss, Flatpak, Snap, entitlements
│   │
│   ├── language_models/             # AI provider registry (Lango-only)
│   │   └── src/provider/
│   │       ├── wolinet.rs           # WolinetLanguageModelProvider + WolID PKCE auth + /v1/models
│   │       └── lango_chat.rs        # Self-contained SSE chat completions client
│   │
│   ├── language_model/ & language_model_core/   # Model traits, registry, stream events
│   ├── agent/ & agent_ui/ & agent_skills/       # Native agent loop, tools, UI panel
│   ├── agent_servers/ & acp_thread/             # Agent Client Protocol (ACP) runtime
│   ├── edit_prediction/ & edit_prediction_ui/   # Inline edit predictions (Zeta)
│   ├── context_server/ & web_search_providers/  # MCP servers & web search
│   │
│   ├── editor/ & multi_buffer/ & rope/ & vim/   # Core text buffer & code editor
│   ├── project/ & worktree/ & fs/ & git*/       # Workspace, filesystem, Git integration
│   ├── language/ & languages/ & lsp/ & grammars/# Tree-sitter + LSP engine
│   ├── terminal_view/ & debugger_ui/ & search/  # Terminal, DAP debugger, project search
│   │
│   ├── workspace/ & ui/ & settings_ui/          # App shell, components, Settings UI
│   ├── onboarding/ & ai_onboarding/             # First-run & Wolinet AI plan onboarding
│   ├── client/ (zed_urls.rs)                    # Service URLs (WolID, Lango, WolinetPesa, Docs)
│   ├── paths/ & release_channel/                # `Wolide` app paths & `com.wolinet.wolide` IDs
│   └── settings/ & settings_content/            # Typed settings schema & JSON migration
│
├── extensions/                      # Staged local extensions (gitignored)
└── vendor/                          # Vendored Rust dependencies
```

---

## 4. Dynamic Model Catalog, Pricing & Auth Contract

- **No Hardcoded Model List:** Wolide never hardcodes a static list of models. The model dropdown in the Agent Panel is populated dynamically from **`GET https://lango.wolinet.com/v1/models`** based on the authenticated user's active Lango configuration, plan tier, usage limits, and pricing/access rules.
- **Usage, Pricing & Access:** Controlled centrally by **Lango** (`lango.wolinet.com`) and **WolinetPesa** (`wolinetpesa.wolinet.com`).
- **Auth Methods:**
  1. **WolID OIDC PKCE** (`https://id.wolinet.com`, Client ID `405277968252921729`, loopback callback `http://127.0.0.1:<port>/auth/callback`) — no manual API keys required.
  2. **OS Keychain** (`LANGO_API_URL`)
  3. **`WOLINET_API_KEY` env var** fallback for headless/CI environments.
