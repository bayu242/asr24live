//! `asr24live-models` — the Model library (migration plan Phase 8).
//!
//! - [`catalog`] — the embedded `catalog.json` generated from
//!   transcribe.cpp's `catalog/` (`scripts/gen-catalog.py`): sizes,
//!   languages, capabilities, the Recommended pick. Listing never
//!   touches the network.
//! - [`download`] — the download manager: direct HF `resolve` URLs,
//!   `reqwest` + rustls, `.part` + HTTP Range resume, progress channel,
//!   Cancel.
//! - [`store`] — XDG model storage (`~/.local/share/asr24live/models/`),
//!   the in-use guard (config `model` path), delete and activate.
//!
//! The GUI (`asr24live-gui::models`) owns presentation; everything here
//! is UI-free and unit-tested.

pub mod catalog;
pub mod download;
pub mod store;

pub use catalog::{
    all_languages, filter, fmt_size, load, recommended, variant_for_file, Catalog, Chip, FileSpec,
    Variant,
};
pub use download::{start, Cancel, Event};
pub use store::{
    activate, activate_path, current_model, delete, ensure_models_dir, in_use, is_downloaded,
    local_files, models_dir, part_path,
};
