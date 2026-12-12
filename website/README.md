# asr24live website

Static marketing site for asr24live. No build step, no dependencies — plain
HTML, CSS and a small progressive-enhancement script.

## Preview locally

```bash
python3 -m http.server -d website 8000
# open http://localhost:8000
```

## Files

| File | Purpose |
|---|---|
| `index.html` | The single landing page (hero, app preview, features, models, install, download). |
| `styles.css` | Dark theme tokens, layout and motion, based on `DESIGN-threads.md`. |
| `script.js` | Theme toggle (dark default, persisted) and staggered scroll reveals; reduced motion is respected. |
| `assets/` | App icon, reused from the project root. |

The dark theme is the live direction; the light FigCraft frames remain on the
first page of the prototype for comparison.

The design source is the FigCraft prototype
`../asr24live-website.figcraft` (light frames plus the “🌙 Dark mode” page).
Exported reference images live in `../design/website-dark-desktop.png` and
`../design/website-dark-mobile.png`.

The embedded app window and model-library rows intentionally stay in the
desktop app's light theme — the website is dark, the product preview is not.

## Motion

- Theme: dark by default; the toggle sits in the left rail after the version
  and in the compact top bar, and the choice is stored in `localStorage`.
- Page load / scroll: 16px rise + fade, 450ms, 70ms stagger.
- HUD: waveform loop 900ms, record-dot pulse 1.6s.
- Hover: 1px lift, lime glow, chevron slide — 160ms ease-out.
- Press: scale to 0.97 for 80ms.
- `prefers-reduced-motion` turns all of it off.

## Deploying

The page is fully static. Publish the `website/` directory with any static
host, or enable GitHub Pages:

1. Repository **Settings → Pages**.
2. **Build and deployment → Source: Deploy from a branch**.
3. Branch `main`, folder `/website`, then save.

The download buttons point at the latest release assets (`v0.1.1` at the
time of writing); update the URLs in `index.html` when a new release is
cut.
