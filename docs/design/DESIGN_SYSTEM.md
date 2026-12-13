# AegisRoll design system (v0, Phase 0)

## 1. Brand idea
**"Instrument panel for a verifiable machine."** AegisRoll's console should feel like a precise engineering instrument: calm, dense but legible, and honest about uncertainty. References: L2BEAT (honest risk framing), Linear (keyboard-first calm), Grafana done beautifully (dense live data), Vercel (restraint). Explicitly **not**: crypto-casino neon, stock purple gradients, glassmorphism, emoji icons, lorem ipsum, or any fake number.

Personality: precise · secure · calm · engineered · candid.

## 2. Principles
1. **Truth over polish.** Every figure carries a source tooltip ("from L1 event", "from node metrics", "from proof public values") and a provenance badge: `LIVE TESTNET`, `LOCAL`, `SIMULATED` or `REPLAY`. Never show finality that hasn't happened.
2. **One primary action per screen.** The accent color is reserved for it, plus focus and links.
3. **Color never stands alone.** Every lifecycle/health state pairs color with an icon shape and a text label (colorblind-safe by construction, not only by palette).
4. **Density with hierarchy.** 14 px base, tabular numerals, mono for hashes; whitespace and weight carry hierarchy rather than boxes and shadows.
5. **Performance is a feature.** If an effect costs a Web Vital, cut the effect.

## 3. Color
Dark-first; light mode is first-class. Tokens live in [`tokens.css`](tokens.css) and are the only allowed color source.

### Lifecycle states (Okabe-Ito-derived, colorblind-safe hue set)
| State | Token | Icon shape | Meaning shown to users |
|---|---|---|---|
| submitted | `--state-submitted` | hollow circle | received by the RPC; no guarantee |
| preconfirmed | `--state-preconfirmed` | circle + tick | leader signed a positional promise; slashable if broken |
| soft | `--state-soft` | filled circle | in a gossiped L2 block; can still be reorged |
| posted | `--state-posted` | square | batch data is on L1; anyone can rebuild state |
| proven | `--state-proven` | diamond | validity proof verified on L1 |
| finalized | `--state-finalized` | shield | past the safety delay; withdrawals claimable |
| reorged | `--state-reorged` | broken circle | soft block dropped; tx re-queued or failed |
| slashed | `--state-slashed` | triangle-alert | leader stake slashed with L1 evidence |

SLO health reuses `--health-ok/warn/crit` (= finalized / posted / slashed hues) with ●/▲/■ shapes.

### Measured contrast (WCAG 2.2; `scripts/check-contrast.py`, enforced in CI)
Text tokens need ≥4.5:1 and form-control borders/focus ≥3:1 against **every** background and surface of the theme. The table shows the minimum across them.

**dark** (min ratio across bg, surface-1, surface-2, surface-3)

| token | min ratio | requirement | pass |
|---|---|---|---|
| `--text` | 12.63:1 | ≥4.5:1 | ✅ |
| `--text-muted` | 6.71:1 | ≥4.5:1 | ✅ |
| `--text-subtle` | 4.89:1 | ≥4.5:1 | ✅ |
| `--accent` | 8.14:1 | ≥4.5:1 | ✅ |
| `--state-submitted` | 6.71:1 | ≥4.5:1 | ✅ |
| `--state-preconfirmed` | 6.66:1 | ≥4.5:1 | ✅ |
| `--state-soft` | 7.36:1 | ≥4.5:1 | ✅ |
| `--state-posted` | 6.82:1 | ≥4.5:1 | ✅ |
| `--state-proven` | 6.18:1 | ≥4.5:1 | ✅ |
| `--state-finalized` | 7.14:1 | ≥4.5:1 | ✅ |
| `--state-reorged` | 11.62:1 | ≥4.5:1 | ✅ |
| `--state-slashed` | 5.94:1 | ≥4.5:1 | ✅ |
| `--focus-ring` | 8.14:1 | ≥3.0:1 | ✅ |
| `--border-input` | 3.70:1 | ≥3.0:1 | ✅ |

**light** (min ratio across bg, surface-1, surface-2, surface-3)

| token | min ratio | requirement | pass |
|---|---|---|---|
| `--text` | 15.18:1 | ≥4.5:1 | ✅ |
| `--text-muted` | 6.33:1 | ≥4.5:1 | ✅ |
| `--text-subtle` | 4.74:1 | ≥4.5:1 | ✅ |
| `--accent` | 5.27:1 | ≥4.5:1 | ✅ |
| `--state-submitted` | 6.33:1 | ≥4.5:1 | ✅ |
| `--state-preconfirmed` | 5.46:1 | ≥4.5:1 | ✅ |
| `--state-soft` | 5.32:1 | ≥4.5:1 | ✅ |
| `--state-posted` | 5.30:1 | ≥4.5:1 | ✅ |
| `--state-proven` | 5.08:1 | ≥4.5:1 | ✅ |
| `--state-finalized` | 5.28:1 | ≥4.5:1 | ✅ |
| `--state-reorged` | 5.59:1 | ≥4.5:1 | ✅ |
| `--state-slashed` | 4.61:1 | ≥4.5:1 | ✅ |
| `--focus-ring` | 5.27:1 | ≥3.0:1 | ✅ |
| `--border-input` | 3.17:1 | ≥3.0:1 | ✅ |

Primary button text on accent: dark 10.02:1 (`#06121c` on `#7cc4fa`), light 6.35:1 (`#ffffff` on `#0a5fb4`).
`--border` and `--border-strong` are decorative separators (WCAG 1.4.11 exempt); interactive control boundaries use `--border-input`.

## 4. Typography
Self-hosted, subset to Latin + punctuation + math symbols, `font-display: swap`, preloaded only for the UI face.
| Role | Family | Use |
|---|---|---|
| Display | Space Grotesk (OFL) | page titles, hero numbers |
| UI | Inter (OFL), `font-variant-numeric: tabular-nums slashed-zero` | everything else |
| Mono | JetBrains Mono (OFL) | hashes, addresses, code, JSON |

Scale: 12 / 13 / 14 (base) / 16 / 20 / 24 / 32 / 44 px. Hashes are middle-truncated (`0x1a2b…9f0e`) with copy and an explorer link.

## 5. Space, radius, elevation, motion
4 px grid (`--space-1..8`); radius 4/6/10 px; elevation mostly borders, with shadows only on overlays (dialog, sheet, palette). Motion 120–250 ms using `transform`/`opacity` only, `--ease-out`; it collapses to 0 under `prefers-reduced-motion`. No animation on data refresh, no parallax, no scroll-jacking, no Lottie.

## 6. Components (built in Phase 11; each has a `/design-system` page story for visual regression)
Button · Input · Select · Dialog · Sheet · Tooltip · Toast · Tabs · DataTable (virtualized) · Badge · StatCard · **LifecycleStepper** · **HashChip** · **AddressChip** · **StateRootChip** (with a "verify against L1" action) · Sparkline · Chart wrappers (uPlot) · Topology canvas · Code/JSON viewer · Skeleton · EmptyState · Command palette.
Every component: keyboard operable, visible focus (`--focus-ring`, 2 px offset), ≥44 px touch targets, live regions for streaming values, designed loading/empty/error/success states.

## 7. Microcopy rules
- Plain English first, with the technical term in parentheses: "Proven on Ethereum (validity proof verified)".
- Say what a state does **not** guarantee: "Preconfirmed: the leader promised this position. Not final until proven."
- Errors give a human message, what to do next, and expandable raw detail (custom contract errors are mapped to friendly text).
- No hype words ("lightning-fast", "trustless", "revolutionary"). Numbers always carry units and a provenance badge.
- Sentence case everywhere; no exclamation marks in system messages.
