# Unki Sling — Design System

A white-canvas, grey-ladder developer tool with one chromatic event: **cobalt**.
Inspired by the clarity and restraint of the Supabase language, but deliberately
a different colour and a desktop-product layout rather than a marketing site.

**Light-only for v0.1.** The white canvas is the design. The only dark surfaces
are code and log panes. No gradients, photography, illustrations or decorative
backgrounds.

---

## 1. Colour

### Brand

| Token | Hex | Use |
| --- | --- | --- |
| `--color-primary` | `#2b4bff` | Filled CTA, active step, live dot, focus accent |
| `--color-primary-deep` | `#1c35cc` | Pressed primary |
| `--color-primary-soft` | `#e9edff` | Selected rows, soft cobalt tags, focus halo |
| `--color-on-primary` | `#ffffff` | Text on cobalt fills |

Cobalt appears sparingly: one filled primary button per viewport, the active
wizard step, the watch dot and the occasional soft tag. It is not a background
colour and not a decorative wash.

### Surfaces

| Token | Hex | Use |
| --- | --- | --- |
| `--color-canvas` | `#ffffff` | Page and card surface |
| `--color-canvas-soft` | `#fafafa` | Alternating bands, inset panels |
| `--color-canvas-night` | `#1c1c1c` | Code blocks, logs, dark product panes |
| `--color-canvas-night-soft` | `#202020` | Nested dark chrome |
| `--color-hairline` | `#dfdfdf` | Default 1 px borders |
| `--color-hairline-strong` | `#c7c7c7` | Secondary buttons, emphasised borders |
| `--color-hairline-cool` | `#ededed` | Table rows, fine chrome |
| `--color-hairline-cool-2` | `#efefef` | Dividers |

### Text

| Token | Hex | Use |
| --- | --- | --- |
| `--color-ink` | `#171717` | Default text; never pure black |
| `--color-ink-secondary` | `#212121` | Emphasis |
| `--color-ink-mute` | `#707070` | Helper text, metadata |
| `--color-ink-mute-2` | `#9a9a9a` | Tertiary text |
| `--color-ink-faint` | `#b2b2b2` | Placeholders, disabled |
| `--color-on-dark` | `#ffffff` | Text on dark panes |

### Status (the only other hues)

| Token | Hex | Use |
| --- | --- | --- |
| `--color-success` | `#0f7b4f` | Successful run, trusted host key |
| `--color-warning` | `#a15c00` | Drift, skipped ownership |
| `--color-danger` | `#b42318` | Failed run, destructive action |
| `--color-info` | `#2b4bff` | Neutral informational state |

Status colour is carried by a small dot, icon or text. Never fill a large area
with it. Do not introduce purple, pink, yellow or other accents.

### Selection and focus

- Selection background: `--color-primary-soft`
- Focus ring: `0 0 0 3px rgba(43, 75, 255, 0.28)`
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
- Level 1: `0 1px 3px rgba(0,0,0,.06)` — hover/active cards
- Level 2: `0 8px 24px rgba(0,0,0,.08)` — composited product panes
- Level 3: `0 16px 48px rgba(0,0,0,.12)` — dialogs

No coloured shadows, glows or gradients.

---

## 5. Components

### Buttons

- **Primary:** cobalt fill, white 14/500 label, 36 px height, 6 px radius,
  16 px horizontal padding. One per viewport.
- **Secondary:** white fill, ink text, 1 px `hairline-strong` border.
- **Ghost:** transparent, ink-mute text; hover `canvas-soft`.
- **Danger:** white fill, danger text, 1 px `rgba(180,35,24,.35)` border.
- **Icon-only:** 32×32, 6 px radius, `aria-label` required.
- Pressed shifts to the deep token; focus uses the focus ring.

### Inputs

- 36 px minimum height, 6 px radius, 1 px hairline, white fill.
- Label: 13 px/500 ink, 6 px below.
- Helper: 13 px mute; error: 13 px danger.
- Focus: cobalt border plus 3 px soft ring.
- Textareas use 13 px mono only for commands/patterns; normal text uses Inter.

### Cards

- White, 1 px hairline, 12 px radius, 24 px padding.
- Title 18/500; metadata 13 mute.
- Deployment cards show the primary action and watch toggle in the card footer.
- No zebra tables; row separators use `hairline-cool`.

### Pills and tags

- Neutral pill: `canvas-soft` fill, ink text, 12/500.
- Watching pill: `primary-soft` fill, cobalt text, live dot.
- Status is a dot + label, not a saturated block.

### Navigation

- 240 px white sidebar with a 1 px right hairline.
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
  upcoming = white with hairline.
- Connector: 1 px hairline. Labels 13/500.
- Sticky summary rail, 320 px, white card.

### Empty states

- Centred, 32 px padding, hairline border, no illustration.
- One sentence of plain language, one primary CTA, optional secondary link.

### First-run composition

Use the product itself as the decoration: a composited pair of live-rendered
panes (a deployment card and a log/plan pane) with a Level 2 shadow, inside a
white canvas. Never use stock imagery or abstract illustrations.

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

- Keep the canvas white and the chrome grey.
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
- Don't use pure black or pure grey text.
- Don't put more than one filled cobalt button in a viewport.
- Don't show raw globs, JSON or engine jargon in the default flow.
- Don't use uppercase labels everywhere; reserve uppercase/micro for table
  headers and pills.

---

## 8. Implementation notes

- Remove `pico.min.css`; ship a single `ui/styles.css` with tokens in `:root`.
- Vendor Inter locally; CSP stays offline.
- Inline SVG icon set in `ui/icons.js` or a `<symbol>` sprite in `index.html`.
- Native `<dialog>` for confirmations; toast for transient results.
- Focus-visible styles are mandatory on every interactive element.
- Respect `prefers-reduced-motion`.
- Keep a visual regression set: home, wizard step 2, deployment detail, activity,
  server test, in 1280×840 and 960×640.
