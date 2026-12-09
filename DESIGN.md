# Unki Sling — Design System

A near-black-canvas, grey-ladder developer tool with one chromatic event:
**cobalt**. Inspired by the clarity and restraint of the Supabase language, but
deliberately a different colour and a desktop-product layout rather than a
marketing site.

**Dark by default.** The near-black canvas is the design. Cards and panels sit
one step above it, and code/log panes are darker still. A light theme is
available in Settings for users who prefer it. No gradients, photography,
illustrations or decorative backgrounds.

---

## 1. Colour

### Brand

| Token | Dark value | Use |
| --- | --- | --- |
| `--primary` | `#3b5bff` | Filled CTA, active step, live dot, focus accent |
| `--primary-deep` | `#2b4bff` | Pressed primary |
| `--primary-ink` | `#8fa8ff` | Cobalt text and icons on dark surfaces |
| `--primary-soft` | `rgba(59,91,255,.18)` | Selected rows, soft cobalt tags, focus halo |
| `--on-primary` | `#ffffff` | Text on cobalt fills |

Cobalt appears sparingly: one filled primary button per viewport, the active
wizard step, the watch dot and the occasional soft tag. It is not a background
colour and not a decorative wash.

In the light theme, `--primary` returns to `#2b4bff`, `--primary-deep` to
`#1c35cc`, `--primary-ink` to `#2b4bff` and `--primary-soft` to `#e9edff`.

### Surfaces

| Token | Dark value | Use |
| --- | --- | --- |
| `--canvas` | `#0e1013` | Page and sidebar |
| `--surface` | `#15181d` | Cards, panels, inputs, secondary buttons |
| `--canvas-soft` | `#1c2026` | Inset panels, hover, table headers |
| `--canvas-night` | `#080a0d` | Code blocks and logs |
| `--canvas-night-soft` | `#222831` | Toasts and nested dark chrome |
| `--hairline` | `#2a3038` | Default 1 px borders |
| `--hairline-strong` | `#3b434f` | Secondary buttons, emphasised borders |
| `--hairline-cool` | `#242a32` | Table rows, fine chrome |
| `--hairline-cool-2` | `#20262d` | Dividers |

The light theme maps `--canvas` and `--surface` to `#ffffff`, `--canvas-soft`
to `#fafafa`, and the hairlines to the original grey ladder.

### Text

| Token | Dark value | Use |
| --- | --- | --- |
| `--ink` | `#f2f4f8` | Default text; never pure white |
| `--ink-secondary` | `#e4e8ee` | Emphasis |
| `--ink-mute` | `#a5acb8` | Helper text, metadata |
| `--ink-mute-2` | `#8b93a0` | Tertiary text |
| `--ink-faint` | `#6b7280` | Placeholders, disabled |
| `--on-dark` | `#e8ebf0` | Text on log and toast surfaces |
| `--on-ink` | `#0c0f13` | Text on light ink fills |

Light theme uses the original `#171717` ink ladder.

### Status (the only other hues)

| Token | Dark value | Use |
| --- | --- | --- |
| `--success` | `#45d19a` | Successful run, trusted host key |
| `--warning` | `#f2b45f` | Drift, skipped ownership |
| `--danger` | `#ff827a` | Failed run, destructive action |
| `--info` | `#8fa8ff` | Neutral informational state |

Status colour is carried by a small dot, icon or text. Soft status tokens
(`--success-soft`, `--warning-soft`, `--warning-faint`, `--danger-soft`,
`--danger-faint`) provide the low-contrast pill and notice backgrounds.
Status is never a large saturated block.

### Selection and focus

- Selection background: `--primary-soft`
- Focus ring: `0 0 0 3px var(--focus-ring)` (`rgba(124,150,255,.45)` in dark,
  `rgba(43,75,255,.28)` in light)
- Overlay: `--overlay` (`rgba(0,0,0,.65)` in dark, `rgba(23,23,23,.36)` in light)
- Disabled: 45 % opacity, no pointer events

---

## 2. Typography

### Family

Vendor **Inter** locally (variable, weights 400–600, OFL) in `ui/fonts/` and load
it with `@font-face`; no runtime network request. Fallback:

```css
font-family: Inter, "Segoe UI", system-ui, -apple-system, sans-serif;
```

Mono: `ui-monospace, SFMono-Regular, Menlo, Consolas, monospace`.

Include `ui/fonts/Inter-OFL.txt`.

### Scale

| Token | Size | Weight | Line height | Tracking | Use |
| --- | --- | --- | --- | --- | --- |
| `display-xxl` | 64 px | 500 | 1.1 | -1.92 px | First-run hero |
| `display-xl` | 48 px | 500 | 1.1 | -1.44 px | Large section opener |
| `display-lg` | 36 px | 500 | 1.15 | -0.72 px | Page title / empty-state title |
| `display-md` | 28 px | 500 | 1.2 | -0.42 px | Detail header |
| `heading-lg` | 22 px | 500 | 1.2 | 0 | Section heading |
| `heading-md` | 18 px | 500 | 1.4 | 0 | Card title |
| `body-lg` | 18 px | 400 | 1.55 | 0 | Lead paragraphs |
| `body-md` | 16 px | 400 | 1.5 | 0 | Default body |
| `body-sm` | 14 px | 400 | 1.45 | 0 | Dense UI text |
| `button-md` | 14 px | 500 | 1 | 0 | Buttons |
| `caption` | 13 px | 400 | 1.45 | 0 | Helper, metadata |
| `micro` | 12 px | 500 | 1.4 | 0 | Pills, table headers |
| `code` | 13 px | 400 | 1.55 | 0 | Logs and code |

Display weight never exceeds 500. Body text is 400. Labels and buttons are 500.

---

## 3. Spacing

8 px base: `2, 4, 8, 12, 16, 24, 32, 48, 64, 96`.

- Page gutters: 32 px
- Card padding: 24 px (feature cards 32 px)
- Section rhythm: 32–48 px in product surfaces
- Form row gap: 16 px
- Inline icon gap: 8 px

Content container: 1120 px max, inside a 240 px sidebar.

---

## 4. Shape and elevation

| Token | Value | Use |
| --- | --- | --- |
| `radius-xs` | 4 px | Inputs, tags |
| `radius-sm` | 6 px | Buttons, code/log blocks (signature) |
| `radius-md` | 8 px | Compact cards, alerts |
| `radius-lg` | 12 px | Deployment cards, wizard panels |
| `radius-xl` | 16 px | Dialogs |
| `radius-full` | 9999 px | Switch, avatar only |

Buttons are square-ish 6 px, never pills.

Elevation:

- Level 0: flat with 1 px hairline (default)
- Level 1: `0 1px 3px rgba(0,0,0,.45)` — hover/active cards
- Level 2: `0 8px 24px rgba(0,0,0,.5)` — composited product panes
- Level 3: `0 16px 48px rgba(0,0,0,.6)` — dialogs

The light theme uses the original softer shadows. No coloured shadows, glows or
gradients.

---

## 5. Components

### Buttons

- **Primary:** cobalt fill, white 14/500 label, 36 px height, 6 px radius,
  16 px horizontal padding. One per viewport.
- **Secondary:** surface fill, ink text, 1 px `hairline-strong` border.
- **Ghost:** transparent, ink-mute text; hover `canvas-soft`.
- **Danger:** surface fill, danger text, 1 px `danger-border` border.
- **Icon-only:** 32×32, 6 px radius, `aria-label` required.
- Pressed shifts to the deep token; focus uses the focus ring.

### Inputs

- 36 px minimum height, 6 px radius, 1 px hairline, surface fill.
- Label: 13 px/500 ink, 6 px below.
- Helper: 13 px mute; error: 13 px danger.
- Focus: cobalt border plus 3 px soft ring.
- Textareas use 13 px mono only for commands/patterns; normal text uses Inter.

### Cards

- Surface fill, 1 px hairline, 12 px radius, 24 px padding.
- Title 18/500; metadata 13 mute.
- Deployment cards show the primary action and watch toggle in the card footer.
- No zebra tables; row separators use `hairline-cool`.

### Pills and tags

- Neutral pill: `canvas-soft` fill, ink text, 12/500.
- Watching pill: `primary-soft` fill, primary-ink text, live dot.
- Status is a dot + label, not a saturated block.

### Navigation

- 240 px canvas sidebar with a 1 px right hairline.
- Items: 36 px height, 8 px radius, 13/500.
- Active item: `canvas-soft` fill, ink text, 2 px cobalt bar on the left.
- Footer: watch status + pause control.

### Log and code panes

- `canvas-night`, 8 px radius, 16 px padding, 13 px mono.
- Stdout: `#d4d4d4`; info: `#a7c0ff`; stderr: `#ff9b9b`; warning: `#ffd28a`.
- Header row: 12/500, `#9a9a9a`, with copy/open actions.
- Maximum height with internal scroll; auto-scroll while running.

### Wizard stepper

- 24 px circles; complete = ink check, active = cobalt fill white number,
  upcoming = surface fill with hairline.
- Connector: 1 px hairline. Labels 13/500.
- Sticky summary rail, 320 px, `canvas-soft` card.

### Empty states

- Centred, 32 px padding, hairline border, no illustration.
- One sentence of plain language, one primary CTA, optional secondary link.

### First-run composition

Use the product itself as the decoration: a composited pair of live-rendered
panes (a deployment card and a log/plan pane) with a Level 2 shadow, inside the
near-black canvas. Never use stock imagery or abstract illustrations.

---

## 6. Layout

- Desktop: 240 px sidebar + 1120 px content.
- Deployment detail: main column + 320 px sticky summary rail.
- Wizard: 880 px centred, 4 steps, summary rail on the right.
- Breakpoints: 1440 wide, 1024 desktop, 768 tablet, <768 mobile.
- Sidebar collapses to a top bar below 900 px.
- Touch targets ≥ 36 px.

---

## 7. Do and don't

### Do

- Keep the canvas near-black and the chrome one step lighter.
- Reserve cobalt for the primary action, active step, watch dot and focus.
- Use 500 weight with negative tracking for display.
- Use 6 px button radii and 1 px hairlines.
- Put code and logs on `canvas-night`.
- Let real product UI be the visual interest.
- Explain errors in plain language with one next action.

### Don't

- Don't add gradients, glows, blobs, photography or illustrations.
- Don't use a second accent colour; status hues only.
- Don't use pill-shaped buttons (switches are the exception).
- Don't use pure black or pure white text.
- Don't put more than one filled cobalt button in a viewport.
- Don't show raw globs, JSON or engine jargon in the default flow.
- Don't use uppercase labels everywhere; reserve uppercase/micro for table
  headers and pills.

---

## 8. Implementation notes

- Ship a single `ui/styles.css` with dark tokens in `:root` and light overrides
  in `:root[data-theme="light"]`.
- `ui/theme.js` runs before the stylesheet, reads `localStorage["unki-theme"]`
  and sets `data-theme`; dark is the fallback.
- The Settings Appearance selector applies and persists the choice immediately.
- Vendor Inter locally; CSP stays offline.
- Inline SVG icon set in `ui/index.html` and `ui/app.js`.
- Native `<dialog>` for confirmations; toast for transient results.
- Focus-visible styles are mandatory on every interactive element.
- Respect `prefers-reduced-motion`.
- Keep a visual regression set: home, wizard step 2, deployment detail, activity,
  server test, in 1280×840 and 960×640, in dark and light.
