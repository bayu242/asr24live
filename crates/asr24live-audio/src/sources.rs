//! Source enumeration — port of `pactl list short sources`.
//!
//! The line format is reproduced from pactl's own source
//! (`src/utils/pactl.c`, `get_source_info_callback` short branch):
//!
//! ```c
//! printf("%u\t%s\t%s\t%s\t%s\n",
//!        i->index, i->name, pa_strnull(i->driver),
//!        pa_sample_spec_snprint(s, ...),          // = Spec::print()
//!        state_table[1+i->state]);                // n/a | RUNNING | IDLE | SUSPENDED
//! ```
//!
//! so the output is byte-identical to `pactl list short sources` — asserted
//! by the `list_matches_pactl` integration test against the real binary.

use std::cell::RefCell;
use std::rc::Rc;

use libpulse_binding as pulse;
use pulse::callbacks::ListResult;
use pulse::context::{Context, FlagSet as ContextFlagSet, State as ContextState};
use pulse::def::SourceState;
use pulse::mainloop::standard::{IterateResult, Mainloop};
use pulse::operation::State as OperationState;

use crate::Error;

/// One audio source as `pactl list short sources` prints it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub index: u32,
    pub name: String,
    /// `pa_strnull()` semantics: `"(null)"` when the server sent none.
    pub driver: String,
    /// `pa_sample_spec_snprint`, e.g. `"s16le 2ch 48000Hz"`.
    pub sample_spec: String,
    /// `state_table[1+state]`: `n/a` | `RUNNING` | `IDLE` | `SUSPENDED`.
    pub state: String,
}

impl std::fmt::Display for Source {
    /// One pactl short-list line (without trailing newline).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}\t{}\t{}\t{}\t{}",
            self.index, self.name, self.driver, self.sample_spec, self.state
        )
    }
}

/// pactl's `state_table[1+state]` (verified against pactl.c and its binary).
fn state_str(state: SourceState) -> &'static str {
    match state {
        SourceState::Invalid => "n/a", // PA_SOURCE_INVALID_STATE
        SourceState::Running => "RUNNING",
        SourceState::Idle => "IDLE",
        SourceState::Suspended => "SUSPENDED",
    }
}

/// `pa_strnull()`: NULL C string → `"(null)"` (glibc printf convention).
fn opt_str(v: &Option<std::borrow::Cow<str>>) -> String {
    v.as_ref()
        .map(|s| s.to_string())
        .unwrap_or_else(|| "(null)".into())
}

/// List every source (monitors included — pactl does). The microphone
/// picker filters those out again with [`input_source_names`].
///
/// Errors are [`Error::Connect`] (no server / connection refused).
pub fn list_sources() -> Result<Vec<Source>, Error> {
    let mut mainloop = Mainloop::new()
        .ok_or_else(|| Error::Connect("cannot create PulseAudio main loop".into()))?;
    let mut context = Context::new(&mainloop, "asr24live")
        .ok_or_else(|| Error::Connect("cannot create PulseAudio context".into()))?;
    context
        .connect(None, ContextFlagSet::NOFLAGS, None)
        .map_err(|e| Error::Connect(format!("{e}")))?;

    // Drive the loop until the connection settles (Ready) or fails.
    wait(&mut mainloop, || {
        matches!(
            context.get_state(),
            ContextState::Ready | ContextState::Failed | ContextState::Terminated
        )
    })?;
    if context.get_state() != ContextState::Ready {
        return Err(Error::Connect("connection to PulseAudio failed".into()));
    }

    let sources = Rc::new(RefCell::new(Vec::new()));
    let introspector = context.introspect();
    let op = introspector.get_source_info_list({
        let sources = Rc::clone(&sources);
        move |result| {
            if let ListResult::Item(info) = result {
                sources.borrow_mut().push(Source {
                    index: info.index,
                    name: opt_str(&info.name),
                    driver: opt_str(&info.driver),
                    sample_spec: info.sample_spec.print(),
                    state: state_str(info.state).to_string(),
                });
            }
        }
    });

    wait(&mut mainloop, || op.get_state() != OperationState::Running)?;

    // Collect before the locals drop (op holds the last Rc clone in its
    // callback; dropping order is reverse-declaration, so `result` — a plain
    // Vec — is safe to move out either way).
    let result = sources.borrow().clone();
    drop(op);
    drop(introspector);
    Ok(result)
}

/// Block until `done()` is true, iterating the main loop between events.
fn wait(mainloop: &mut Mainloop, mut done: impl FnMut() -> bool) -> Result<(), Error> {
    loop {
        if done() {
            return Ok(());
        }
        match mainloop.iterate(true) {
            IterateResult::Success(_) => {}
            IterateResult::Quit(_) => {
                return Err(Error::Connect("PulseAudio main loop quit".into()))
            }
            IterateResult::Err(e) => return Err(Error::Connect(format!("{e}"))),
        }
    }
}

/// Whether a source name is a **capture** device.
///
/// PulseAudio lists monitor sources (what you *hear* coming out of an
/// output) alongside real microphones, and `alsa_output.*` is an output
/// card's monitor by construction — neither can record, so neither
/// belongs in the microphone picker.
pub fn is_input_name(name: &str) -> bool {
    !name.ends_with(".monitor") && !name.starts_with("alsa_output.")
}

/// Input source names only — the Settings microphone dropdown (Python
/// `list_mic_sources()`, minus the output/monitor entries it used to
/// show too). Degrades to an empty list on any failure, exactly like
/// Python (`except Exception: return []`).
///
/// The full pactl-parity list stays available as [`list_sources`].
pub fn input_source_names() -> Vec<String> {
    list_sources()
        .map(|v| {
            v.into_iter()
                .map(|s| s.name)
                .filter(|n| is_input_name(n))
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Golden line captured from this machine's real `pactl list short sources`.
    #[test]
    fn display_is_a_pactl_short_line() {
        let s = Source {
            index: 57,
            name: "alsa_output.usb-0c76_USB_PnP_Audio_Device_EEPROM_-00.iec958-stereo.monitor"
                .into(),
            driver: "PipeWire".into(),
            sample_spec: "s16le 2ch 48000Hz".into(),
            state: "SUSPENDED".into(),
        };
        assert_eq!(
            s.to_string(),
            "57\talsa_output.usb-0c76_USB_PnP_Audio_Device_EEPROM_-00.iec958-stereo.monitor\tPipeWire\ts16le 2ch 48000Hz\tSUSPENDED"
        );
    }

    /// The microphone picker's filter: capture devices only.
    #[test]
    fn input_filter_drops_outputs_and_monitors() {
        for input in [
            "alsa_input.pci-0000_00_1f_3.analog-stereo",
            "alsa_input.usb-MACROSILICON_USB_Video-02.analog-stereo",
            "bluez_input.AA_BB_CC_DD_EE_FF.1",
        ] {
            assert!(is_input_name(input), "{input} must stay");
        }
        for output in [
            "alsa_output.pci-0000_00_1f_3.analog-stereo.monitor",
            "alsa_output.usb-MACROSILICON_USB_Video-02.analog-stereo",
            "auto_null.monitor",
        ] {
            assert!(!is_input_name(output), "{output} must go");
        }
    }

    /// pactl's `state_table[1+state]` — all four enum values.
    #[test]
    fn state_strings_match_pactl_table() {
        assert_eq!(state_str(SourceState::Invalid), "n/a");
        assert_eq!(state_str(SourceState::Running), "RUNNING");
        assert_eq!(state_str(SourceState::Idle), "IDLE");
        assert_eq!(state_str(SourceState::Suspended), "SUSPENDED");
    }

    /// `pa_strnull` semantics for a missing driver.
    #[test]
    fn null_driver_renders_as_pactl_does() {
        assert_eq!(opt_str(&None), "(null)");
        assert_eq!(opt_str(&Some("PipeWire".into())), "PipeWire");
    }
}
