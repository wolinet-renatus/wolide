<div align="center">
  <img src="./assets/branding/wolide/wolide-logo.svg" alt="Wolide by Wolinet Technology" width="460" />

  <h1>Wolide</h1>
  <p><strong>Sovereign High-Performance AI Code Editor by Wolinet Technology</strong></p>

  <p>
    <a href="https://ai.wolinet.com/"><img src="https://img.shields.io/badge/Wolinet_AI-Platform-1163ec?style=for-the-badge" alt="Wolinet AI Platform" /></a>
    <a href="https://docs.wolinet.com/"><img src="https://img.shields.io/badge/Docs-docs.wolinet.com-4975f0?style=for-the-badge" alt="API Documentation" /></a>
    <a href="https://dev.wolinet.com/"><img src="https://img.shields.io/badge/Console-dev.wolinet.com-93b3f9?style=for-the-badge" alt="Developer Console" /></a>
    <a href="https://lango.wolinet.com/health/liveliness"><img src="https://img.shields.io/badge/Gateway-Lango_v1-0b1220?style=for-the-badge" alt="Lango Gateway" /></a>
  </p>

  <p>
    Powered exclusively by <a href="https://lango.wolinet.com/"><strong>Lango</strong></a> (Wolinet AI Gateway) for authentication, models, autonomous coding agents, curated skills, persistent memory, Wolinet Deep Search (WDS), and MCP tools.
  </p>
</div>

---

## Overview

**Wolide** is Wolinet Technology's native, GPU-accelerated desktop code editor designed for speed, clarity, and sovereign AI coding workflows. Every AI request, model catalog lookup, authentication session, and agent tool call flows strictly through **`https://lango.wolinet.com`** — with zero third-party vendor keys stored on user devices and zero direct external AI endpoints.

- **Default Model:** `Wolinet Max` (fast metered tier: `Wolinet Pro Tier`, dynamic discovery via `GET /v1/models`)
- **Unified Auth:** Direct **Lango Auth** (`https://lango.wolinet.com/ui/login/?redirect_to=https%3A%2F%2Flango.wolinet.com%2Fui%2F`, ready for Google/GitHub IdP SSO via Lango) + OS keychain storage + manual `WOLINET_API_KEY` fallback
- **One Key, Full Stack:** Chat completions (REST + SSE), tool calling, coding agents (`agent_wl_*`), 21 auto-injected skills, Wolinet Deep Search (WDS), persistent memory, embeddings, and MCP servers
- **Extensions:** Managed through the **Wolide Marketplace** (hosted and monitored by Wolinet Technology)
- **Releases:** Distributed exclusively via **Cloudflare R2** (`https://releases.wolinet.com/wolide`)

---

## Brand Identity & Palette

Wolide inherits its visual language directly from the official **Wolinet AI** wordmark:

| Token | Hex | Preview / Usage |
|---|---|---|
| Primary Deep Electric Blue | `#1163ec` | Primary gradient start, focus accents, CTAs |
| Primary Mid Azure | `#4975f0` | Mid gradient stop, interactive highlights |
| Primary Highlight Sky | `#93b3f9` | Gradient highlight, borders, light accents |
| Surface Dark Navy | `#0b1220` | App icon background, dark chrome surfaces |
| Surface Edge Navy | `#121f3a` | Elevated panels & subtle radial glow |

All icons (macOS `.icns` + PNGs, Windows multi-size `.ico`, web favicons, and SVGs) live in [`assets/branding/wolide/`](./assets/branding/wolide/) and can be regenerated anytime:

```bash
python3 scripts/generate_wolide_brand_assets.py
```

---

## Installation & Releases

Binary builds are published to Cloudflare R2 (`wolide-releases`) across `stable`, `preview`, and `nightly` channels:

- **macOS (Intel `x86_64` & Apple Silicon `aarch64`):** `https://releases.wolinet.com/wolide/stable/`
- **Windows (`x86_64`):** `https://releases.wolinet.com/wolide/stable/`
- **Linux (`x86_64`):** `https://releases.wolinet.com/wolide/stable/`

See [`WOLIDE_RELEASES.md`](./WOLIDE_RELEASES.md) for the R2 bucket layout, release script (`scripts/publish-wolide-r2.sh`), and GitHub Actions workflow (`.github/workflows/wolide-release.yml`).

---

## Developing Wolide

### Prerequisites
- Rust toolchain matching [`rust-toolchain.toml`](./rust-toolchain.toml) (`1.100.0`)
- macOS (Intel or Apple Silicon), Linux, or Windows build tooling

### Build & Run
```bash
# Fast check on the Lango-only AI provider crate
cargo check -p language_models

# Optimized release build (current platform)
cargo build --release --package zed
```

### Platform Development Guides
- [Building for macOS](./docs/src/development/macos.md)
- [Building for Linux](./docs/src/development/linux.md)
- [Building for Windows](./docs/src/development/windows.md)

---

## Licensing

Wolide is developed and distributed by **Wolinet Technology** under a dual notice:

- **Wolide Branding, Assets, Lango Integration & Release Tooling:** Governed by [`WOLINET_LICENSE`](./WOLINET_LICENSE) (© 2026 Wolinet Technology).
- **Underlying Upstream Source Code:** Based on [Zed](https://github.com/zed-industries/zed), licensed under **GPL-3.0-or-later** ([`LICENSE-GPL`](./LICENSE-GPL)) with **Apache-2.0** components ([`LICENSE-APACHE`](./LICENSE-APACHE)) where marked.

Third-party Rust dependency licenses are verified with [`cargo-about`](https://github.com/EmbarkStudios/cargo-about). Any crate added locally without a published license should specify `publish = false` under `[package]`.

---

## Wolinet Technology

Built and maintained by **Wolinet Technology** — [ai.wolinet.com](https://ai.wolinet.com/) · [docs.wolinet.com](https://docs.wolinet.com/) · [dev.wolinet.com](https://dev.wolinet.com/)
