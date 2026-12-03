//! What the engine does for the profile editor of the UI: user profiles are
//! saved to their directory, then every profile is loaded again and handed to
//! the input manager, which resyncs the devices that use a changed one.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use klight_api::{
    InputProfileDraft, InputProfileInfo, InputProfileOrigin, LedBehaviorInfo,
    ProfilePreviewRequest, ProfilePreviewState, ProfileProbe, UserProfileHooks,
};
use klight_input::feedback::WidgetState;
use klight_input::midi::{control_change, note_on};
use klight_input::user::{delete_user_profile, save_user_profile};
use klight_input::{ControllerProfile, InputManager, ProfileOrigin, ProfileSet};
use klight_model::input_map::InputMessage;
use klight_model::Rgb8;

/// Where the profiles are read from.
#[derive(Clone)]
pub struct ProfileDirs {
    pub qlcplus: PathBuf,
    pub builtin: PathBuf,
    pub user: PathBuf,
}

impl ProfileDirs {
    fn reload(&self) -> ProfileSet {
        ProfileSet::load(&self.qlcplus, &self.builtin, Some(&self.user))
    }
}

pub fn profile_info(id: String, p: ControllerProfile, origin: ProfileOrigin) -> InputProfileInfo {
    InputProfileInfo {
        origin: match origin {
            ProfileOrigin::Qlcplus => InputProfileOrigin::Qlcplus,
            ProfileOrigin::Builtin => InputProfileOrigin::Builtin,
            ProfileOrigin::User => InputProfileOrigin::User,
        },
        source: p.source,
        tested_on_hardware: p.tested_on_hardware,
        id,
        name: p.name,
        default_active: p.default_active,
        behaviors: p
            .behaviors
            .into_iter()
            .map(|b| LedBehaviorInfo {
                channel: b.channel,
                label: b.label,
            })
            .collect(),
    }
}

/// The bytes a draft sends to light `request.message`, or why it cannot.
pub fn preview(request: ProfilePreviewRequest) -> Result<Vec<u8>, String> {
    let color = Rgb8::parse_hex(&request.color)
        .ok_or_else(|| format!("invalid color {:?}, expected #rrggbb", request.color))?;
    // The wizard tries colors before the profile has a name; a saved one needs it.
    let mut draft = request.draft;
    if draft.name.trim().is_empty() {
        draft.name = "Preview".to_owned();
    }
    let value = serde_json::to_value(&draft).map_err(|e| e.to_string())?;
    let profile = ControllerProfile::from_json(value).map_err(|e| e.to_string())?;
    let bytes = match request.state {
        ProfilePreviewState::Active => {
            profile.render(&request.message, WidgetState::Active, color, true)
        }
        ProfilePreviewState::Inactive => {
            profile.render(&request.message, WidgetState::Inactive, color, true)
        }
        ProfilePreviewState::Dark => profile.render_dark(&request.message),
    };
    bytes.ok_or_else(|| "this profile sends nothing for that control".to_owned())
}

/// The bytes the profile wizard sends to a controller for `probe`: built here,
/// with the code that feeds the controllers, never by the client.
pub fn probe_bytes(probe: ProfileProbe) -> Result<Vec<u8>, String> {
    match probe {
        ProfileProbe::Value { message, value } => {
            if value > 127 {
                return Err(format!("value {value} is over 127"));
            }
            match message {
                InputMessage::MidiNote { channel, note } => {
                    Ok(note_on(channel, note, value).to_vec())
                }
                InputMessage::MidiCc {
                    channel,
                    controller,
                } => Ok(control_change(channel, controller, value).to_vec()),
                InputMessage::Os2lButton { .. }
                | InputMessage::Os2lCmd { .. }
                | InputMessage::Key { .. } => {
                    Err("only a note or a controller can be tested".to_owned())
                }
            }
        }
        ProfileProbe::Preview { request } => preview(request),
    }
}

/// The hooks behind `PUT`/`DELETE /api/input-profiles/user/{id}` and
/// `GET /api/input-profiles/{id}/toml`.
pub fn user_profile_hooks(dirs: ProfileDirs, inputs: Arc<InputManager>) -> UserProfileHooks {
    // One change at a time: write, reload, swap.
    let lock = Arc::new(Mutex::new(()));
    UserProfileHooks {
        save: {
            let (dirs, inputs, lock) = (dirs.clone(), inputs.clone(), lock.clone());
            Arc::new(move |id: &str, draft: InputProfileDraft| {
                let value = serde_json::to_value(&draft).map_err(|e| e.to_string())?;
                let _guard = lock
                    .lock()
                    .map_err(|_| "profile editor is busy".to_owned())?;
                let profile =
                    save_user_profile(&dirs.user, id, value).map_err(|e| e.to_string())?;
                inputs.set_profile_set(dirs.reload());
                Ok(profile_info(id.to_owned(), profile, ProfileOrigin::User))
            })
        },
        delete: {
            let (dirs, inputs, lock) = (dirs, inputs.clone(), lock);
            Arc::new(move |id: &str| {
                let _guard = lock
                    .lock()
                    .map_err(|_| "profile editor is busy".to_owned())?;
                let removed = delete_user_profile(&dirs.user, id).map_err(|e| e.to_string())?;
                if removed {
                    inputs.set_profile_set(dirs.reload());
                }
                Ok(removed)
            })
        },
        toml: Arc::new(move |id: &str| {
            let (_, profile) = inputs.profiles().into_iter().find(|(i, _)| i == id)?;
            profile.to_toml().ok()
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use klight_api::{ProfileColorDraft, ProfileKindDraft, SimpleLedDraft};

    fn draft(kind: ProfileKindDraft) -> InputProfileDraft {
        InputProfileDraft {
            name: "Mine".into(),
            source: Some("created with the KLight profile wizard".into()),
            tested_on_hardware: true,
            kind,
            simple_leds: vec![SimpleLedDraft {
                note: true,
                index: 82,
                on: 1,
            }],
            inactive_brightness: 0.25,
        }
    }

    #[test]
    fn a_sysex_draft_previews_the_bytes_it_would_send() {
        use klight_model::input_map::InputMessage;
        let request = |state, color: &str| ProfilePreviewRequest {
            draft: draft(ProfileKindDraft::RgbSysex {
                template: "F0 7D {index} {r} {g} {b} F7".into(),
                max: 127,
            }),
            message: InputMessage::MidiNote {
                channel: 0,
                note: 11,
            },
            state,
            color: color.into(),
        };
        assert_eq!(
            preview(request(ProfilePreviewState::Active, "#ff8000")).unwrap(),
            vec![0xF0, 0x7D, 11, 127, 63, 0, 0xF7]
        );
        // Inactive is dimmed by the profile's own factor (0.25).
        assert_eq!(
            preview(request(ProfilePreviewState::Inactive, "#ff0000")).unwrap(),
            vec![0xF0, 0x7D, 11, 31, 0, 0, 0xF7]
        );
        assert_eq!(
            preview(request(ProfilePreviewState::Dark, "#ffffff")).unwrap(),
            vec![0xF0, 0x7D, 11, 0, 0, 0, 0xF7]
        );
        assert!(preview(request(ProfilePreviewState::Active, "red")).is_err());
        let broken = ProfilePreviewRequest {
            draft: draft(ProfileKindDraft::RgbSysex {
                template: "90 {r}".into(),
                max: 127,
            }),
            ..request(ProfilePreviewState::Active, "#ff0000")
        };
        assert!(preview(broken).is_err());
    }

    /// The bytes of a probe are built by the engine, never sent by the client.
    #[test]
    fn a_probe_becomes_the_bytes_the_engine_would_send() {
        use klight_model::input_map::InputMessage;
        let value = |message, value| probe_bytes(ProfileProbe::Value { message, value });
        let note = InputMessage::MidiNote {
            channel: 2,
            note: 11,
        };
        let cc = InputMessage::MidiCc {
            channel: 0,
            controller: 7,
        };
        assert_eq!(value(note.clone(), 5).unwrap(), vec![0x92, 11, 5]);
        assert_eq!(value(cc, 127).unwrap(), vec![0xB0, 7, 127]);
        assert!(value(note.clone(), 128).is_err());
        let key = InputMessage::Key {
            code: "KeyA".into(),
            ctrl: false,
            shift: false,
            alt: false,
        };
        assert!(value(key, 1).is_err());
        // A plain LED of the draft: on with its own value, off with 0 (render_simple).
        let button = InputMessage::MidiNote {
            channel: 0,
            note: 82,
        };
        let preview = |state| {
            probe_bytes(ProfileProbe::Preview {
                request: ProfilePreviewRequest {
                    draft: draft(ProfileKindDraft::OnOff { on: 127, off: 0 }),
                    message: button.clone(),
                    state,
                    color: "#ffffff".into(),
                },
            })
        };
        assert_eq!(
            preview(ProfilePreviewState::Active).unwrap(),
            vec![0x90, 82, 1]
        );
        assert_eq!(
            preview(ProfilePreviewState::Dark).unwrap(),
            vec![0x90, 82, 0]
        );
    }

    /// The wizard previews colors before the user has named the profile.
    #[test]
    fn a_draft_without_a_name_still_previews() {
        use klight_model::input_map::InputMessage;
        let mut d = draft(ProfileKindDraft::RgbSysex {
            template: "F0 7D {index} {r} {g} {b} F7".into(),
            max: 127,
        });
        d.name = "  ".into();
        let request = ProfilePreviewRequest {
            draft: d,
            message: InputMessage::MidiNote {
                channel: 0,
                note: 11,
            },
            state: ProfilePreviewState::Active,
            color: "#ff0000".into(),
        };
        assert_eq!(
            preview(request).unwrap(),
            vec![0xF0, 0x7D, 11, 127, 0, 0, 0xF7]
        );
    }

    /// The protocol's draft must stay readable as a controller profile.
    #[test]
    fn every_kind_of_draft_is_a_valid_profile() {
        let kinds = [
            ProfileKindDraft::None,
            ProfileKindDraft::OnOff { on: 127, off: 0 },
            ProfileKindDraft::Palette {
                colors: vec![ProfileColorDraft {
                    value: 5,
                    color: "#ff0000".into(),
                }],
            },
            ProfileKindDraft::RgbSysex {
                template: "F0 7D {index} {r} {g} {b} F7".into(),
                max: 127,
            },
        ];
        for kind in kinds {
            let value = serde_json::to_value(draft(kind)).unwrap();
            let p = ControllerProfile::from_json(value).unwrap();
            assert_eq!(p.name, "Mine");
            assert!(p.tested_on_hardware);
            assert_eq!(p.simple_leds.len(), 1);
            assert_eq!(p.inactive_brightness, 0.25);
        }
    }
}
