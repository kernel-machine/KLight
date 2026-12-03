//! What the engine does for the profile editor of the UI: user profiles are
//! saved to their directory, then every profile is loaded again and handed to
//! the input manager, which resyncs the devices that use a changed one.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use klight_api::{
    InputProfileDraft, InputProfileInfo, InputProfileOrigin, LedBehaviorInfo, UserProfileHooks,
};
use klight_input::user::{delete_user_profile, save_user_profile};
use klight_input::{ControllerProfile, InputManager, ProfileOrigin, ProfileSet};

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
