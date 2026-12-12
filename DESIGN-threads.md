---
version: "DESIGN.md Pro"
name: Threads Analysis
analyzedBy: getdesign.md
source: "https://getdesign.md/design-md/threads"
license: "getdesign.md License — https://getdesign.md/license"
# Third-party analysis, not affiliated with Threads. Keep the analyzedBy, source and license lines when copying or sharing this file.
description: "An analysis of Threads's design language — a monochrome, content-first social shell set in the platform system face on white, where a black pill-cornered Log in button, hairline-divided post rows inside one rounded 640px column, a grey sign-in panel and a hand-drawn yellow trending marker carry the whole brand."

colors:
  primary: "#000000"
  on-primary: "#ffffff"
  link-blue: "#0095f6"
  trending-highlight: "#faea4e"
  trending-ink: "#002a06"
  canvas: "#ffffff"
  surface-soft: "#f5f5f5"
  surface-field: "#fafafa"
  surface-selected: "#f0f0f0"
  scrim: "#4c4c4c"
  hairline: "#d9d9d9"
  hairline-column: "#d5d5d5"
  ink: "#000000"
  ink-secondary: "#424242"
  ink-muted: "#999999"
  focus-blue: "#1877f2"
  notification-red: "#ff0034"
  brand-lime: "#c6f432"

typography:
  display:
    fontFamily: system-ui
    fontSize: 32px
    fontWeight: 800
    lineHeight: 44.8px
    letterSpacing: 0
  title:
    fontFamily: system-ui
    fontSize: 20px
    fontWeight: 700
    lineHeight: 25px
    letterSpacing: 0
  page-title:
    fontFamily: system-ui
    fontSize: 20px
    fontWeight: 600
    lineHeight: 25px
    letterSpacing: 0
  choice:
    fontFamily: system-ui
    fontSize: 16px
    fontWeight: 700
    lineHeight: 21px
    letterSpacing: 0
  body:
    fontFamily: system-ui
    fontSize: 15px
    fontWeight: 400
    lineHeight: 21px
    letterSpacing: 0
  body-strong:
    fontFamily: system-ui
    fontSize: 15px
    fontWeight: 600
    lineHeight: 21px
    letterSpacing: 0
  meta:
    fontFamily: system-ui
    fontSize: 13px
    fontWeight: 400
    lineHeight: 18.2px
    letterSpacing: 0
  meta-strong:
    fontFamily: system-ui
    fontSize: 13px
    fontWeight: 600
    lineHeight: 18.2px
    letterSpacing: 0
  caption:
    fontFamily: system-ui
    fontSize: 12px
    fontWeight: 400
    lineHeight: 16.8px
    letterSpacing: 0

rounded:
  none: 0px
  sm: 8px
  md: 10px
  lg: 16px
  xl: 20px
  xxl: 24px
  full: 9999px

spacing:
  xxs: 4px
  xs: 8px
  sm: 12px
  md: 16px
  lg: 24px
  xl: 28px
  xxl: 32px
  section: 48px

components:
  button-primary:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.on-primary}"
    typography: "{typography.body-strong}"
    rounded: "{rounded.md}"
    padding: 0px 16px
    height: 34px
  button-choice:
    backgroundColor: "{colors.canvas}"
    textColor: "{colors.ink}"
    typography: "{typography.body-strong}"
    rounded: "{rounded.lg}"
    padding: 28px
    height: 80px
  button-choice-dialog:
    backgroundColor: "{colors.canvas}"
    textColor: "{colors.ink}"
    typography: "{typography.choice}"
    rounded: "{rounded.xl}"
    padding: 24px 20px 24px 24px
    height: 95px
  button-text-link:
    backgroundColor: "{colors.surface-soft}"
    textColor: "{colors.ink-muted}"
    typography: "{typography.body}"
    rounded: "{rounded.none}"
    padding: 0px
  button-post-action:
    backgroundColor: "{colors.canvas}"
    textColor: "{colors.ink-secondary}"
    typography: "{typography.meta}"
    rounded: "{rounded.none}"
    height: 36px
  button-overflow:
    backgroundColor: "{colors.canvas}"
    textColor: "{colors.ink}"
    rounded: "{rounded.full}"
    size: 20px
  feed-column:
    backgroundColor: "{colors.canvas}"
    textColor: "{colors.ink}"
    typography: "{typography.body}"
    rounded: "{rounded.xxl}"
    width: 640px
  post-row:
    backgroundColor: "{colors.canvas}"
    textColor: "{colors.ink}"
    typography: "{typography.body}"
    padding: 12px 24px
  signin-panel:
    backgroundColor: "{colors.surface-soft}"
    textColor: "{colors.ink}"
    typography: "{typography.title}"
    rounded: "{rounded.xxl}"
    padding: 32px 24px 28px 24px
    width: 337px
  dialog-signup:
    backgroundColor: "{colors.canvas}"
    textColor: "{colors.ink}"
    typography: "{typography.display}"
    rounded: "{rounded.lg}"
    padding: 48px 56px 56px
    width: 520px
  dialog-scrim:
    backgroundColor: "{colors.scrim}"
  media-frame:
    backgroundColor: "{colors.surface-field}"
    rounded: "{rounded.sm}"
  avatar-frame:
    backgroundColor: "{colors.surface-field}"
    rounded: "{rounded.full}"
    size: 36px
  search-field:
    backgroundColor: "{colors.surface-field}"
    textColor: "{colors.ink}"
    typography: "{typography.body}"
    rounded: "{rounded.lg}"
    padding: 12px 16px
    height: 44px
  nav-sidebar:
    backgroundColor: "{colors.canvas}"
    textColor: "{colors.ink}"
    typography: "{typography.body}"
    padding: 0px 15px
    width: 230px
  nav-item:
    backgroundColor: "{colors.canvas}"
    textColor: "{colors.ink}"
    typography: "{typography.body}"
    rounded: "{rounded.sm}"
    height: 32px
  nav-item-active:
    backgroundColor: "{colors.surface-selected}"
    textColor: "{colors.ink}"
    typography: "{typography.body}"
    rounded: "{rounded.sm}"
    height: 32px
  nav-wordmark:
    textColor: "{colors.ink}"
    width: 123px
    height: 24px
  page-header:
    backgroundColor: "{colors.canvas}"
    textColor: "{colors.ink}"
    typography: "{typography.page-title}"
    height: 72px
  footer-links:
    backgroundColor: "{colors.canvas}"
    textColor: "{colors.ink-muted}"
    typography: "{typography.caption}"
  trending-marker:
    backgroundColor: "{colors.trending-highlight}"
    textColor: "{colors.trending-ink}"
    typography: "{typography.meta}"
  topic-tag:
    textColor: "{colors.link-blue}"
    typography: "{typography.body-strong}"
  mention-link:
    textColor: "{colors.link-blue}"
    typography: "{typography.body}"
  post-meta:
    textColor: "{colors.ink-muted}"
    typography: "{typography.body}"
  verified-badge:
    backgroundColor: "{colors.link-blue}"
    textColor: "{colors.on-primary}"
    rounded: "{rounded.full}"
  notification-dot:
    backgroundColor: "{colors.notification-red}"
    rounded: "{rounded.full}"
---

## Overview

Threads is a reading surface first and a brand second. The signed-out web app is a three-part shell on pure white: a 230px left rail with a black wordmark and outline icons, a 640px feed column, and a 337px sign-in panel. Everything is set in the system face at 15px in black. There is no hero and no marketing band; the first thing on screen is other people's posts.

Content is separated by hairlines, not cards. Post rows have no fill or radius; a 1px rule between them and one rounded outline around the column do the structuring. Shape gets generous only where the reader is asked to sign in: the grey panel at 24px, the modal at 16px, the choice tiles at 16–20px.

Color is almost absent. Black carries the one solid button (Log in), blue marks topic tags, mentions and the verified tick, and a yellow highlighter stroke behind "Trending:" is the only flourish. A 70% black scrim and the white "Say more with Threads" modal open over the page on load.

**Key Characteristics:**
- System font stack only, 15px body with 21px line height, weights 400–800
- Pure white canvas with black text and one black filled button
- One 640px feed column outlined in `{colors.hairline-column}` with 24px bottom corners and a faint 12px shadow
- Post rows separated by 1px `{colors.hairline}` rules, never boxed
- Grey `{colors.surface-soft}` sign-in panel with a white choice tile inside it
- Blue reserved for links, topic tags and the verified badge
- A yellow marker-pen highlight behind trending labels as the only ornament

## Colors

### Brand & Accent
- **Threads Black** (`{colors.primary}`): the fill of the Log in button and the color of the wordmark and every outline icon.
- **On Black** (`{colors.on-primary}`): the label on the Log in button and the tick inside the verified badge.
- **Link Blue** (`{colors.link-blue}`): topic tags beside usernames ("Star Wars", "Los Angeles"), @mentions inside post text, and the verified badge fill.
- **Trending Yellow** (`{colors.trending-highlight}`): the hand-drawn highlighter stroke behind "Trending: …" labels
- **Trending Green Ink** (`{colors.trending-ink}`): the near-black green text printed on the yellow marker.

### Surface
- **White** (`{colors.canvas}`): page, left rail, feed column, post rows, the modal and the choice tiles.
- **Panel Grey** (`{colors.surface-soft}`): the sign-in panel in the right column.
- **Field Grey** (`{colors.surface-field}`): the search field, avatar placeholders and media frames while they load.
- **Selected Grey** (`{colors.surface-selected}`): the rounded highlight behind the current page in the left rail.
- **Scrim** (`{colors.scrim}`): the solid read of the 70% black backdrop behind the sign-up modal.
- **Hairline** (`{colors.hairline}`): rules between post rows, the sign-in panel outline, the search field outline and the dialog choice tile outline.
- **Column Line** (`{colors.hairline-column}`): the slightly darker outline around the feed column.

### Text
- **Ink** (`{colors.ink}`): usernames, post text, headings and rail labels.
- **Ink Soft** (`{colors.ink-secondary}`): like, reply, repost and share counts beside the action icons.
- **Ink Muted** (`{colors.ink-muted}`): time stamps, the panel subtitle, "Log in with username instead", the search placeholder and footer links.

### Semantic
- **Focus Blue** (`{colors.focus-blue}`): the 2px ring (outside a 2px white gap) that marks the selected choice tile in the sign-up modal.
- **Notification Red** (`{colors.notification-red}`): the small dot on the Home icon that flags new activity.

## Typography

### Font Family
Threads loads no web font. Every element uses the stack `system-ui, -apple-system, BlinkMacSystemFont, Roboto, Helvetica, Arial, sans-serif`: SF Pro on Apple devices, Segoe UI on Windows, Roboto on Android.

### Hierarchy

| Token | Size | Weight | Line height | Letter spacing | Use |
|---|---|---|---|---|---|
| `display` | 32px | 800 | 44.8px | 0 | Modal headline "Say more with Threads" |
| `title` | 20px | 700 | 25px | 0 | Panel heading "Log in or sign up for Threads" |
| `page-title` | 20px | 600 | 25px | 0 | Column header "Home", "Search" |
| `choice` | 16px | 700 | 21px | 0 | Modal choice label "Continue with Instagram" |
| `body` | 15px | 400 | 21px | 0 | Post text, rail labels, time stamps, search input |
| `body-strong` | 15px | 600 | 21px | 0 | Usernames, topic tags, Log in, panel choice label |
| `meta` | 13px | 400 | 18.2px | 0 | Action counts, "Trending:" prefix |
| `meta-strong` | 13px | 600 | 18.2px | 0 | Trending topic name on the marker |
| `caption` | 12px | 400 | 16.8px | 0 | Footer links and copyright |

### Principles
- Body copy and nearly all chrome share 15/21. Hierarchy inside a post comes from weight (600 username against 400 text) and color (black against grey time), not size.
- Weight 800 appears only on the modal headline; panel headings stop at 700, the page header at 600.
- Line heights are a fixed 1.4 ratio on small text (13/18.2, 12/16.8) and 1.25 on 20px headings.
- No uppercase, no tracking changes, no italics in the chrome.

### Note on Font Substitutes
Use `system-ui` first. Where a fixed face is required, Inter at the same sizes and weights is the closest neutral match.

## Layout

### Spacing System
Spacing runs from `{spacing.xxs}` 4px to `{spacing.section}` 48px in small, mostly even steps. Post rows use 12px vertical by 24px horizontal padding; the sign-in panel uses 32/24/28; the modal opens with 48px on top and 56px on the other sides.

### Grid & Container
At 1440px the shell is three fixed columns: the 230px rail (200px-wide items), the 640px feed column starting at x=250, and the 337px panel 12px to its right. A 72px header strip above the column holds the page title; the column outline starts below it.

### Whitespace Philosophy
Posts stack tightly, separated only by a rule, so a screen holds five or six. The generous space lives around the shell: empty canvas right of the panel and a long empty rail above More.

### Responsive Strategy

#### Breakpoints

| Breakpoint | Behavior |
|---|---|
| ≥ 1200px | Full three-column shell: rail, 640px feed, sign-in panel |
| 1024–1199px | Sign-in panel drops; rail and feed remain |
| 700–1023px | Rail collapses to a 68px icon strip; feed column stays centered |
| ≤ 699px | Single column; the rail becomes a bottom bar and a 102px signed-out header appears |
| ≤ 520px | Feed spans the full width without its outline radius |

#### Touch Targets
Rail items are 32px tall across a 200px width, post action buttons are 36px tall, the Log in button is 34px and the choice tiles are 80–95px.

#### Collapsing Strategy
Content keeps priority: the panel goes first, then rail labels, and the feed column is never narrowed below its readable width before it becomes full-bleed.

#### Image Behavior
Post media sits in an 8px-rounded frame aligned with the post text, at its own aspect ratio. Avatars are 36px circles.

## Elevation & Depth

| Level | Treatment | Use |
|---|---|---|
| 0 | Flat, no shadow | Rail, post rows, page header, panel |
| 1 | `rgba(0,0,0,0.04) 0 0 12px` plus 1px `{colors.hairline-column}` outline | Feed column |
| 2 | White surface over a 70% black scrim | Sign-up modal |
| Ring | 2px white gap then 2px `{colors.focus-blue}` | Selected choice tile in the modal |

### Decorative Depth
No gradients, glows or layered shadows. The column's 12px shadow reads as a soft edge; the modal's depth comes from the scrim, not a shadow.

## Shapes

### Border Radius Scale

| Token | Value | Use |
|---|---|---|
| `none` | 0px | Post rows, text link, post action buttons |
| `sm` | 8px | Rail items, media frames |
| `md` | 10px | Log in button |
| `lg` | 16px | Search field, panel choice tile, modal |
| `xl` | 20px | Modal choice tile |
| `xxl` | 24px | Sign-in panel, feed column bottom corners |
| `full` | 9999px | Avatars, overflow button, verified badge, notification dot |

### Photography Geometry
Avatars are circles. Post images keep their native aspect ratio inside an 8px-rounded frame and never bleed to the column edge.

## Components

### Buttons

**`button-primary`**: the black "Log in" button at the foot of the rail's link list. A 200 × 34px block filled with `{colors.primary}`, white `body-strong` label, `{rounded.md}` 10px corners, 0 16px padding and a 1px border of the same black. It is the only filled button on the signed-out pages.

**`button-choice`**: the "Continue with Instagram" tile inside the grey sign-in panel. A white 287 × 80px tile with `{rounded.lg}` corners and 28px padding, an Instagram glyph on the left and a `body-strong` label. It has no border; the white-on-grey contrast defines it.

**`button-choice-dialog`**: the larger "Continue with Instagram" tile inside the modal. 408 × 95px, white, `{rounded.xl}` 20px corners, padding 24/20/24/24, a full-color Instagram app icon, a centered 16px/700 `choice` label and a chevron on the right. It carries a 1px `{colors.hairline}` outline and, by default, the double focus ring in `{colors.focus-blue}`.

**`button-text-link`**: "Log in with username instead" under the panel tile. Plain `body` text in `{colors.ink-muted}` on the panel grey, centered, with no fill, border or padding of its own.

**`button-post-action`**: the four actions under every post (like, reply, repost, share). Each is a 36px-tall transparent hit area holding a 20px black outline icon and, when non-zero, a `meta` count in `{colors.ink-secondary}`.

**`button-overflow`**: the "…" control at the right end of each post header. A 20px circular hit area with three black dots and no fill.

### Cards & Containers

**`feed-column`**: the 640px white column holding the posts, with a 1px `{colors.hairline-column}` outline, square top corners under the page header, `{rounded.xxl}` 24px bottom corners and the faint 12px shadow.

**`post-row`**: one post. Padding 12px 24px, a 36px avatar on the left, then a header line (username, optional topic tag, time, overflow button), the text, optional media and the action row. A 1px `{colors.hairline}` top border separates it from the post above; there is no fill or radius.

**`signin-panel`**: the right-column panel. `{colors.surface-soft}` fill, 1px `{colors.hairline}` outline, `{rounded.xxl}` corners and 32/24/28 padding. It holds the heading "Log in or sign up for Threads", a muted subtitle, the `button-choice` tile and the text link.

**`dialog-signup`**: the modal that opens on load. A 520 × 330px white box with `{rounded.lg}` corners and 48/56/56 padding, the 32px/800 headline "Say more with Threads", a two-line `{colors.ink-muted}` subtitle and the `button-choice-dialog` tile. It has no close button in view; Escape dismisses it, and it opens again as the reader scrolls the feed.

**`dialog-scrim`**: the full-viewport backdrop behind the modal, a 70% black layer that reads as `{colors.scrim}` and dims the whole shell.

**`media-frame`**: the container for images and video posters in a post. `{rounded.sm}` 8px corners with a `{colors.surface-field}` placeholder until the media loads.

**`avatar-frame`**: the 36px circle that holds each profile photo, `{rounded.full}` with a `{colors.surface-field}` placeholder fill. The photo itself is user content.

### Inputs & Forms

**`search-field`**: the only input, at the top of the Search page's column. A 590 × 44px `{colors.surface-field}` field with a 1px `{colors.hairline}` outline, `{rounded.lg}` corners and 12px 16px padding. A grey magnifier icon sits on the left and the placeholder "Search" is `{colors.ink-muted}` in `body`; typed text is `{colors.ink}`.

### Navigation

**`nav-sidebar`**: the fixed 230px left rail with 0 15px padding. From top to bottom: the wordmark, Home, New thread, Search, a gap, Messages, Activity, Profile, Insights, the Log in button and, pinned to the bottom, More. Each item pairs a 20px outline icon with a `body` label.

**`nav-item`**: a rail row, 200 × 32px, white with `{rounded.sm}` corners, black icon and label. No borders or dividers.

**`nav-item-active`**: the current page's row, identical in size but filled with `{colors.surface-selected}`, and its icon switches from outline to solid (the filled house on Home, the bold magnifier on Search).

**`nav-wordmark`**: the black "threads" logotype with its @-shaped mark, 123 × 24px, at the top left of the rail.

**`page-header`**: the 72px strip above the feed column with the current page name ("Home", "Search") in 20px/600 `page-title`.

**`footer-links`**: the centered list under the sign-in panel: © 2026, Threads Terms, Privacy Policy, Cookies Policy and others, in 12px `caption` `{colors.ink-muted}` and wrapping over three centered lines.

### Signature Components

**`trending-marker`**: the label above a promoted post. A small trend-arrow icon, then "Trending:" in 13px `meta` and the topic name in `meta-strong`, both in `{colors.trending-ink}`, printed over a hand-drawn `{colors.trending-highlight}` highlighter stroke with ragged ends rather than a rectangle.

**`topic-tag`**: the community or topic link after a username, separated by a small grey chevron and preceded by an emoji-sized icon. Set in `body-strong` `{colors.link-blue}`.

**`mention-link`**: an @handle inside post text, `body` weight in `{colors.link-blue}` with no underline.

**`post-meta`**: the relative time ("21h", "9h") after the username or topic tag, `body` in `{colors.ink-muted}`.

**`verified-badge`**: the small `{colors.link-blue}` scalloped badge with a white tick that follows verified usernames.

**`notification-dot`**: a small `{colors.notification-red}` dot on the top-right of the Home icon in the rail.

## asr24live components

The app's own components, built on the tokens above (design source: `asr24live-desktop.figcraft`, page "🖥 UI with logo"; implemented in `crates/asr24live-gui`). The brand lime `#C6F432` is the one palette addition — frontmatter token `brand-lime`, used for the logo tile, the hotkey-hint chip, the Download action and the progress fill.

### Brand & Logo

**`logo-mark`**: concept B "Voice Line 24" — a solid black capsule (outer pill with a true interior hole) whose right side carries the digits "24". Black on transparent, 256 × 256 (`design/asr24live-mark-v5.svg`).

**`logo-icon`**: the app icon — a full-bleed `{colors.brand-lime}` tile with ≈ 21 % corner radius (r20 of a 96-unit box), the mark centered at 66 % with 16 px padding (`design/asr24live-icon-v6.svg` → `assets/icon.svg` + `icon-{16,32,64,128,256}.png`). Used at 40 × 40 in the window header, as the `.desktop` `Icon=` (hicolor scalable + 16–256 px), as the 32 px tray icon (embedded in the binary) and as the 256 px window icon.

**`logo-icon-white`**: white glyph on a *transparent* background (no tile) for dark trays and panels (`assets/icon-white*`). The capsule interior is a real hole (merged `evenodd` path), so the digits stay legible instead of turning into a white blob.

### Home

**`app-header`**: the shared top row — `logo-icon` 40 × 40, the `asr24live` wordmark (20/700), a spacer, the screen nav link and the `status-pill`.

**`status-pill`**: r999 `{colors.surface-soft}` pill, pad 6/12, an 8 px dot + 13 px `{colors.ink-secondary}` label: `Running` with a `{colors.notification-red}` dot when the daemon is up; `Stopped` with a `{colors.ink-muted}` dot and a 1 px `{colors.hairline}` border when it is down.

**`daemon-card`**: the hero card — `{colors.surface-soft}`, r16, pad 24/24/20. Title row `Running — pid N` (20/700) / `Not running`, the `hotkey-hint` chip, the 13 px `{colors.ink-secondary}` explainer ("The transcript is typed into whatever input field has focus."), then `button-primary` (`Stop daemon` / `Start daemon`) beside `button-outline` (`Save & restart`).

**`hotkey-hint`**: r8 `{colors.brand-lime}` chip holding the current global hotkey in black — the branded accent that carries the one number the user must know.

**`transcript-card`**: one recent log entry — `card-row` (white, 1 px hairline, r12) with the transcript text (15 px) over the meta line `2 min ago · transcribed in 1.4 s` (13 px `{colors.ink-muted}`). Section label `RECENT TRANSCRIPTS`, last three entries; empty state "No transcripts yet — press the hotkey to record."

**`home-footer`**: `~/.config/asr24live/config.json · ~/.local/state/asr24live/transcripts.log` in 13 px muted.

### Settings

**`field-language`**: the Language row's pick-list lists `Auto-detect` plus exactly the languages the catalog advertises for the **selected model** (real `catalog.json` data: whisper-large-v3-turbo 100, qwen3-asr 30, parakeet-tdt 1, nemotron 32 regional BCP-47 codes), sorted by English name — the config keeps the bare code. A regional code shows its region only when the model lists several of that language (`English (United States)` / `English (United Kingdom)`), so `ja-JP` reads `Japanese`. The menu is height-capped (320 px) and scrolls. Switching models resets a language the new model does not advertise to `Auto-detect`; a stale value from an older config stays visible with a red 13 px warning under the row, and `Save` is refused until it is fixed.

### Model library

**`dialog-model-library`** (fig `Modal — Model library`): 520 × 554 white box, r20, drop shadow 0/12/40 at 20 % black, no hairline, over `dialog-scrim` (40 % black). Header pad 20/24/12 with the 18/700 title `Model library` and a chrome-less `#999999` `✕`; body pad 8/24/24/24 on a 12 px rhythm. The list is **speech-to-text only**: catalog entries without `capabilities.transcribe` (Silero VAD, SAVA, `lang-id-voxlingua107`, `smart-turn`, the diarization-only checkpoints) are never listed, and the language union behind the Settings picker ignores them too.

**`library-tabs`**: `Installed` / `Download`, underline style — 14 Medium label (active ink, inactive `#999999`) over a 2 px black underline (transparent when inactive), gap 20, pad 6/2. Deliberately not pills (the size chips below are). `Installed` = variants whose file sits in the models dir (default when there is at least one, else `Download`); `Download` = the whole catalog, where a local row shows `Use`/`Delete` instead of `Download`. Search + size chips apply inside both tabs.

**`search-field-modal`**: `#FAFAFA` input, 1 px hairline, r10, pad 10/14 — filters the rows by file name.

**`language-filter`**: a pick-list beside the search field (`#FAFAFA`, hairline, r10, pad 10/14, 175 wide, menu height-capped at 320) listing `Any language` plus every **base** language the catalog advertises, name-sorted. Base languages, so a model that only advertises `en-US` still answers English. Filters the rows to models that speak that language; combines with the search, size chips and tab.

**`size-chip`**: r999, pad 6/14, 13 px — selected = black fill with white label, unselected = white with hairline border. Chips: All / Small (< 250 MB) / Medium (≤ 1 GB) / Large (> 1 GB), decimal sizes as the fig writes them.

**`model-row`**: one row per variant (its smallest quant), 472 wide, white, 1 px hairline, r12, pad 14/16, gap 10. Top line: `name.gguf` (13 px ink) + badges; bottom line: meta `536 MB · 100 languages · auto language detection` (12 px muted, wraps inside the row) beside the actions — `Download` (`button-lime`), and once local `Use` (white hairline) plus `Delete` (red text link, 12 px).

**`badge-recommended`**: r6, pad 3/9, Medium 11 — `{colors.brand-lime}` fill, black label.

**`badge-in-use`**: same geometry — black fill, white label `✓ In use`; marks the model the config points at, and blocks `Delete` while shown.

**`download-progress`**: replaces the actions while a transfer runs — 6 px bar (r3, `#EDEDED` track, `{colors.brand-lime}` fill), then `42% · 460 MB of 1.1 GB` (12 Medium `{colors.ink-secondary}`) and a chrome-less `Cancel` (12 px `#999999`). Cancel keeps the `.part` file; the next download resumes it.

**`library-footer`**: `Saved to ~/.local/share/asr24live/models/ · downloads resume automatically` (12 px muted). ⚠ Design sync: the fig still reads `~/models/`; the app shows the XDG path, and the fig's `Choose a local file…` link is gone — the models dir is the only source of models.

### Delete prompt

**`dialog-delete-prompt`** (fig `Prompt — Confirm delete`): 400 wide white box, r16, pad 24, gap 16, riding above the modal on the same 40 % scrim (backdrop click cancels, the modal stays open). Title `Delete model?` (16/700); body `<file> (<size>) will be deleted from ~/.local/share/asr24live/models.\nYou can download it again at any time.` (14 px `{colors.ink-secondary}`, line-height 1.5); actions right-aligned: `button-outline` `Cancel` and the red `Delete` (`#FF0034`, white label, r10, pad 10/18).

**`in-use-warning`**: 8 px `{colors.notification-red}` dot + 13 px red `It's currently in use · set another model first.` — while it shows, the `Delete` button is disabled.

## Do's and Don'ts

### Do
- Keep the canvas pure white and the text pure black; let grey carry only secondary information.
- Build hierarchy with weight on a 15/21 system-font base.
- Separate posts with a single 1px hairline and keep rows unfilled and square.
- Reserve generous radii (16–24px) for panels, tiles and the modal that ask the reader to act.
- Use black for the one filled button and keep it to one per view.
- Keep blue for links, topic tags and the verified badge only.
- Use outline icons for inactive rail items and solid icons for the active one.
- Place the yellow marker only behind trending labels.

### Don't
- Don't wrap individual posts in cards, shadows or tinted fills.
- Don't introduce a brand font, uppercase labels or letter spacing.
- Don't use blue or yellow for buttons or backgrounds.
- Don't round the top corners of the feed column; it hangs from the page header.
- Don't add borders between rail items or color their labels.
- Don't take colors from avatars, post images or videos into the interface.
