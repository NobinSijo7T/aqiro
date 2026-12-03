# AQIRO design system

## Product thesis

AQIRO is a desktop search launcher for Windows and Linux. Its one job is to help people find and open apps, files, and useful information quickly from one keyboard-first surface. The signature is a calm, paper-and-ink interface with a subtle Japanese pattern layer; the pattern belongs to AQIRO's theme collection and stays behind functional content.

Keep the launcher compact and direct. Search is the primary action, result titles carry the strongest hierarchy, and keyboard commands stay visible as supporting guidance. Settings and onboarding can use the same editorial type pairing while giving dense controls enough room to remain readable.

## Layout

The launcher opens as a focused overlay at the configured size (860 × 560 px by default). Keep this order: brand and mode selection, search and mode-specific controls, results or focused task content, keyboard hints. The results view may split into a list and preview pane; collapse the preview before reducing result readability. Settings use a persistent tab row and a scrollable content area. On narrower widths, tabs scroll horizontally rather than overlap.

- **Compact:** one result column; preview and secondary details move below or remain hidden until requested.
- **Regular:** results may sit beside a preview. Keep the search field and mode selector in the same positions.
- Preserve keyboard operation, visible selection, and a pointer hover state for every interactive control.

## Type

Use Instrument Serif sparingly for AQIRO's wordmark and large section titles. Use Archivo for short labels and IBM Plex Mono for search, settings values, and keyboard hints. Keep body and utility text at least 10.5 pt before user scaling; the Base Font Size setting scales the whole interface from 14 to 18 pt.

| Role | Face | Base size |
| --- | --- | ---: |
| Display and section titles | Instrument Serif | 24–40 pt |
| Result title | Instrument Serif | 18 pt |
| Search and editable values | IBM Plex Mono | 12.5–17 pt |
| Supporting text and labels | Archivo or IBM Plex Mono | 10.5–14 pt |

## Color

The active theme supplies semantic tokens. Do not use a theme's accent as small text unless the measured contrast passes; use primary or secondary text tokens for readable copy. Keep focus, selected, error, warning, and success states distinct by shape or label as well as color. The built-in AQIRO Editorial theme is the reference palette:

| Role | Light | Dark | Contrast on base surface |
| --- | --- | --- | --- |
| Canvas | `#FBF9F3` | `#1E1E1E` | — |
| Primary text | `#1E1E1E` | `#FBF9F3` | 15.83:1 |
| Secondary text | `#605950` | `#B0AAA0` | 6.56:1 / 7.23:1 |
| Accent | `#B8472A` | `#CE5E3E` | 5.02:1 / 4.20:1 |
| Elevated surface | `#FFFFFF` | `#2C2B29` | — |

Contrast figures use the source palette values against the canvas. Accent is for controls and indicators, not small text. The theme validator repairs text contrast for imported and adaptive themes, including selected results.

## Surfaces and motion

Use flat, translucent window chrome only where the operating system supports it. Keep wallpaper tint and Japanese pattern overlays low contrast and behind content. Avoid adding decorative cards or dividers where spacing already groups content. Motion is brief, optional, and disabled when the operating system requests reduced motion.

## Accessibility floor

- Small text meets at least 4.5:1 contrast; large or bold text may use the relevant WCAG AA threshold.
- Static desktop text is at least 10.5 pt before user scaling.
- Custom-drawn controls publish meaningful accessibility labels and selected state.
- Keyboard navigation exposes the same actions as pointer interaction.
- Dark and light themes preserve readable text and a visible focus indicator.
