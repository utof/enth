//! The REAPER scripts (`scripts/reaper/*.lua`), embedded in the binary so `enth rpp scripts --to DIR` works from an
//! installed `enth` with no source checkout. A test compares each with the file in the repository.

/// One embedded script.
#[derive(Clone, Copy, Debug)]
pub struct Script {
    /// The file name (`enth_export_patch.lua`).
    pub name: &'static str,
    /// Its text, as in `scripts/reaper/`.
    pub text: &'static str,
    /// An action to load in REAPER (true), or a helper the actions load from their own folder (false).
    pub action: bool,
    /// What the action is called in REAPER (empty for a helper).
    pub title: &'static str,
}

/// The five scripts: the three actions, then the two helpers they load.
pub const SCRIPTS: &[Script] = &[
    Script {
        name: "enth_export_patch.lua",
        text: include_str!("../../../scripts/reaper/enth_export_patch.lua"),
        action: true,
        title: "enth: export patch",
    },
    Script {
        name: "enth_apply_patch.lua",
        text: include_str!("../../../scripts/reaper/enth_apply_patch.lua"),
        action: true,
        title: "enth: apply patch",
    },
    Script {
        name: "enth_write_automation.lua",
        text: include_str!("../../../scripts/reaper/enth_write_automation.lua"),
        action: true,
        title: "enth: write automation",
    },
    Script {
        name: "enth_exchange.lua",
        text: include_str!("../../../scripts/reaper/enth_exchange.lua"),
        action: false,
        title: "",
    },
    Script {
        name: "enth_capture.lua",
        text: include_str!("../../../scripts/reaper/enth_capture.lua"),
        action: false,
        title: "",
    },
];
