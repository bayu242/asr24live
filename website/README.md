# asr24live website

Static marketing site for asr24live. No build step, no dependencies — plain
HTML and CSS.

## Preview locally

```bash
python3 -m http.server -d website 8000
# open http://localhost:8000
```

## Files

| File | Purpose |
|---|---|
| `index.html` | The single landing page (hero, app preview, features, models, install, download). |
| `styles.css` | Design tokens and layout, following `DESIGN-threads.md`. |
| `assets/` | App icon, reused from the project root. |

The design source is the FigCraft prototype
`../asr24live-website.figcraft` (Desktop 1440 and Mobile 390 frames).
Exported reference images live in `../design/website-desktop.png` and
`../design/website-mobile.png`.

## Deploying

The page is fully static. Publish the `website/` directory with any static
host, or enable GitHub Pages:

1. Repository **Settings → Pages**.
2. **Build and deployment → Source: Deploy from a branch**.
3. Branch `main`, folder `/website`, then save.

The download buttons point at the `v0.1.0` release assets; update the URLs
in `index.html` when a new release is cut.
