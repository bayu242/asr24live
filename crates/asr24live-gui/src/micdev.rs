//! Microphone options for the Settings ▸ Microphone pick-list.
//!
//! The picker lists **input** sources only (`alsa_output.*` and
//! `*.monitor` entries are dropped upstream by
//! `asr24live_audio::input_source_names`), and each one is shown as a
//! short human label instead of the raw PulseAudio id:
//!
//! ```text
//! alsa_input.pci-0000_00_1f_3.analog-stereo
//!   → Analog stereo · pci-0000 00 1f 3
//! ```
//!
//! The label is what the field and the dropdown menu draw; the id is
//! what gets written to `source` in `config.json`. Labels are capped at
//! [`widgets::LABEL_MAX`] because iced draws them unwrapped (see the
//! constant).

use std::fmt;

use crate::widgets;

/// One dropdown entry: the PulseAudio source name (saved to config)
/// plus the short label shown in the field and the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mic {
    pub name: String,
    pub label: String,
}

impl Mic {
    pub fn new(name: impl Into<String>) -> Mic {
        let name = name.into();
        let label = label(&name);
        Mic { name, label }
    }
}

impl fmt::Display for Mic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

/// The pick-list options, in PulseAudio's order.
pub fn options(names: Vec<String>) -> Vec<Mic> {
    names.into_iter().map(Mic::new).collect()
}

/// The config's current `source` as the option to preselect — found in
/// `options` when possible, otherwise built from the raw name (an
/// output/monitor saved by an older version, or a list still loading).
pub fn selected(options: &[Mic], source: &str) -> Option<Mic> {
    if source.trim().is_empty() {
        return None;
    }
    options
        .iter()
        .find(|m| m.name == source)
        .cloned()
        .or_else(|| Some(Mic::new(source)))
}

/// `alsa_input.pci-0000_00_1f_3.analog-stereo` → `Analog stereo ·
/// pci-0000 00 1f 3`.
///
/// Rules: drop the driver prefix (`alsa_input.` …), split the rest into
/// device + profile on the last dot, prettify both, and keep the device
/// alone when the pair would not fit.
fn label(name: &str) -> String {
    // "alsa_input.pci-0000_00_1f_3.analog-stereo" → "pci-0000_00_1f_3.analog-stereo"
    let rest = name.split_once('.').map_or(name, |(_, tail)| tail);
    // → device "pci-0000_00_1f_3", profile "analog-stereo"
    let (device, profile) = match rest.rsplit_once('.') {
        Some((d, p)) if !d.is_empty() => (d, p),
        _ => ("", rest),
    };

    let device = pretty_device(device);
    let profile = pretty_profile(profile);

    let joined = match (device.is_empty(), profile.is_empty()) {
        (true, true) => name.replace('_', " "),
        (true, false) => profile.clone(),
        (false, true) => device.clone(),
        (false, false) => format!("{profile} · {device}"),
    };
    if joined.chars().count() <= widgets::LABEL_MAX {
        return joined;
    }
    // Too long: the device is what tells two identical cards apart, so
    // it wins over the profile.
    widgets::ellipsize(
        if device.is_empty() {
            joined.as_str()
        } else {
            device.as_str()
        },
        widgets::LABEL_MAX,
    )
}

/// `usb-0c76_USB_PnP_Audio_Device_EEPROM_-00` → `0c76 USB PnP Audio
/// Device EEPROM -00` — the `usb-` bus tag carries no information and
/// costs the characters the serial at the end needs. `pci-` stays: its
/// tail *is* the bus address.
fn pretty_device(device: &str) -> String {
    let trimmed = device.strip_prefix("usb-").unwrap_or(device);
    trimmed.replace('_', " ")
}

/// `analog-stereo` → `Analog stereo`; a numeric profile (`bluez_input
/// … .1`) is dropped — it says nothing about the sound.
fn pretty_profile(profile: &str) -> String {
    let spaced = profile.replace(['-', '_'], " ");
    if !spaced.chars().any(|c| c.is_ascii_alphabetic()) {
        return String::new();
    }
    let mut chars = spaced.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_card_keeps_profile_and_device() {
        assert_eq!(
            Mic::new("alsa_input.pci-0000_00_1f_3.analog-stereo").label,
            "Analog stereo · pci-0000 00 1f 3"
        );
    }

    #[test]
    fn long_device_names_stay_inside_the_field() {
        // Both shapes from the field screenshot — they used to spill
        // out of the popup.
        let usb = Mic::new("alsa_input.usb-0c76_USB_PnP_Audio_Device_EEPROM_-00.analog-stereo");
        assert!(
            usb.label.chars().count() <= widgets::LABEL_MAX,
            "{}",
            usb.label
        );

        let cam = Mic::new("alsa_input.usb-MACROSILICON_USB_Video-02.analog-stereo");
        assert!(
            cam.label.chars().count() <= widgets::LABEL_MAX,
            "{}",
            cam.label
        );
        // …and still name the device.
        assert!(cam.label.contains("MACROSILICON"), "{}", cam.label);
    }

    #[test]
    fn numeric_profiles_are_dropped() {
        assert_eq!(
            Mic::new("bluez_input.AA_BB_CC_DD_EE_FF.1").label,
            "AA BB CC DD EE FF"
        );
    }

    #[test]
    fn nameless_input_degrades_gracefully() {
        assert_eq!(Mic::new("").label, "");
        assert_eq!(Mic::new("only-a-name").label, "Only a name");
    }

    #[test]
    fn selected_falls_back_to_the_raw_name() {
        let opts = options(vec!["alsa_input.pci-0000_00_1f_3.analog-stereo".into()]);
        assert_eq!(
            selected(&opts, "alsa_input.pci-0000_00_1f_3.analog-stereo"),
            Some(opts[0].clone())
        );
        // Saved by an older version, absent from the list: still shown.
        let legacy = selected(&opts, "alsa_output.pci-0000_00_1f_3.analog-stereo.monitor");
        assert!(legacy.is_some());
        assert_eq!(selected(&opts, "  "), None);
    }
}
