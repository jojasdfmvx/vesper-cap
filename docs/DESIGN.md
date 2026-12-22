# Shared design tokens

This is the shared visual reference for the v0.1 UI Foundation. It translates
[`design/ui-description.md`](design/ui-description.md) and the accompanying
reference renders into reusable choices; it is not a pixel-perfect measurement
of those flat renders. The text description establishes the near-black,
crimson, and steel-grey palette and the visual hierarchy. Values marked
**starting point** below are implementation defaults to keep the UI coherent,
not claims that an exact RGB value or measurement was specified by the mockups.

## Color

| Token | Starting value | Use |
| --- | --- | --- |
| `canvas` | `#0B0B0D` | App canvas and deepest background; the reference calls for a near-black in this range. |
| `surface` | `#151518` | Main panel and tab background. |
| `surface-raised` | `#202024` | Control rows, cards, and raised inset surfaces. |
| `border-subtle` | `#39393E` | Quiet separators and inactive outlines. |
| `frame-steel` | `#77777D` | Steel-grey window and preview frame details. |
| `text-primary` | `#D4D1CC` | High-priority labels and values in a warm steel-grey. |
| `text-secondary` | `#97969A` | Supporting labels and status details. |
| `text-disabled` | `#68686D` | Disabled tab labels and icons; keep them distinguishable from the background without implying availability. |
| `accent-crimson` | `#B32635` | Active tab outline/glow, enabled toggles, and restrained brand emphasis. |
| `accent-crimson-strong` | `#E0444C` | Small alert/recording details and the brightest edge of an accent; do not use for large text blocks. |

These hex values are a shared starting palette, not measured color samples. Keep
contrast readable and let steel-grey structure, rather than extra saturated
colors, carry most of the frame and dividers. A recording badge is a status
indicator, not a substitute for the active-tab treatment.

## Typography

- **Cinzel** is the title and header face: app wordmark, panel headings, and
  short ornamental headings. Prefer title case or restrained small caps; do not
  set long control labels in the display face. The bundled variable TTF supports
  weights from 400 through 900.
- **Roboto** is the control and body face: tab captions, settings labels,
  dropdown values, status text, and longer explanatory copy. Use the bundled
  Regular and Bold TTFs for normal and emphasized UI text.
- Starting sizes: 24 px Cinzel for the main title, 16 px Cinzel for section
  headings, 14 px Roboto for primary controls/body, and 12 px Roboto for compact
  status/supporting text. These are UI starting points; preserve readable text
  before shrinking a label to fit.
- Use normal-weight Roboto for controls and reserve bold for selected values or
  short emphasis. Keep uppercase tab captions in Roboto with modest tracking;
  Cinzel small caps are for the brand/title hierarchy, not every label.

## Spacing, shape, and layout metrics

Use a 4 px base spacing unit and compose layouts from this compact scale:

| Token | Value | Typical use |
| --- | ---: | --- |
| `space-1` | 4 px | Icon/text gap, tight inset |
| `space-2` | 8 px | Compact control padding |
| `space-3` | 12 px | Tab and row internal gaps |
| `space-4` | 16 px | Standard panel/row padding |
| `space-6` | 24 px | Column and section separation |
| `space-8` | 32 px | Major inset or frame slice boundary |

Starting corner radii are 4 px for compact controls, 8 px for rows/cards, and
12 px for larger preview surfaces. Use square geometry for fine dividers and
ornamental frame edges; do not round the nine-slice corners. Use 1 px for subtle
separators and 1–2 px for interactive outlines. These are consistent starting
metrics, not measured values from the render.

The tab row has five equal-width targets, with each icon above a compact,
all-caps caption. Keep the header, divider, tab row, settings column, and
optional preview visually distinct. Capture and Audio use the same control-row
height and padding so the two panels align. Keep the reference's left controls
and right framed preview relationship when a panel opts into a preview.

## Frame and nine-slice convention

The initial ornate frame uses **exactly 32 px on each edge** as the nine-slice
inset: left = 32, top = 32, right = 32, bottom = 32. Preserve those corner
regions without scaling; stretch or tile only the center/edge regions as
appropriate for the rendering path. Keep corner gems and decorative joins
inside their corner patches. Validate the rendered frame at each slice seam so
no ornament is clipped or doubled. This is a contract for frame assets, not a
request to add skin artwork in this font-and-token change.

## Tabs and states

| State | Visual treatment | Interaction |
| --- | --- | --- |
| Active: Capture or Audio | Crimson border/glow or restrained crimson gradient over a dark surface; primary-contrast icon and caption. | Enabled, keyboard-focusable, and selectable. Exactly one working panel is selected at a time. |
| Unselected but available: Capture or Audio | Dark surface with a subtle steel/grey outline; no active crimson glow. | Enabled and selectable; focus feedback must remain visible. |
| Disabled: Encoder, Replay Buffer, or Gallery | Muted `text-disabled` icon and caption on a quiet dark surface, with no active glow. | Not clickable, not keyboard-activatable, and no hover state. These tabs are visible placeholders, not implemented panels. |

Do not use disabled styling for an available but unselected tab. The three
unimplemented tabs remain visibly present to match the five-tab reference, but
must not look interactive or claim functionality.

## Bundled font provenance and notices

The files in `assets/fonts/` are standalone asset files. Keep the matching
license notices beside them; Rust crate license checks do not replace these
font notices.

- **Cinzel**: variable `Cinzel[wght].ttf`, Google Fonts repository
  [`google/fonts`](https://github.com/google/fonts), path
  `ofl/cinzel/Cinzel[wght].ttf`, pinned at repository commit
  `ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9`. The accompanying
  `OFL.txt` is the SIL Open Font License 1.1 notice from that same commit.
- **Roboto**: `Roboto-Regular.ttf` and `Roboto-Bold.ttf`, official
  [`googlefonts/roboto-2`](https://github.com/googlefonts/roboto-2) Android
  release **v2.138** (tag commit
  `ab4876f650a4aeb9b661c83fee47f908c739bb70`), from `roboto-android.zip`.
  The accompanying `Apache-2.0.txt` is the release's Apache License 2.0 file.

SHA-256 (lowercase hex):

| File | SHA-256 |
| --- | --- |
| `Cinzel[wght].ttf` | `f4d83d34d1f6c741193e4acf4b3dff9531e5a67b6aa65228d00a7db72a4e0f34` |
| `OFL.txt` | `f5a242cf68ad6ebd0603b3359a74c593ca080318a681035be5296ba2c6b04ae6` |
| `Roboto-Regular.ttf` | `797e35f7f5d6020a5c6ea13b42ecd668bcfb3bbc4baa0e74773527e5b6cb3174` |
| `Roboto-Bold.ttf` | `36f3709dea3e3ce3c6aedc058079e55980825f898f1e901d091c73c40de8bab1` |
| `Apache-2.0.txt` | `c71d239df91726fc519c6eb72d318ec65820627232b2f796219e87dcf35d0ab4` |
