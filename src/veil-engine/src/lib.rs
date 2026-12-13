pub mod capability;
pub mod coordinator;
pub mod devices;
pub mod driver_policy;
pub mod fakes;
pub mod maintenance;
pub mod native;
pub mod payload;
pub mod planner;
pub mod process;
pub mod recovery;
pub mod screen_list;
pub mod session;
pub mod topology;
mod vdd_activation;
pub mod vdd_mode;

pub use capability::{
    looks_like_device_path, resolved_screen_name, short_monitor_id, BundledVddAvailability,
    DisplaySnapshot, Gate, KeepOffAction, KeepOffPlan, PathRole, PathRow, Roles, ScreenIdentity,
};
pub use coordinator::{DriverStatus, RecoveryCoordinator, RecoveryCoordinatorHooks};
pub use devices::{
    enumerate_bundled_instances, override_bundled_instances, BundledInstanceOverride,
};
pub use native::{
    CcdAbi, CcdApi, CcdConstants, CcdFrame, DisplayConfigModeInfo, DisplayConfigPathInfo,
    DisplayConfigPathSourceInfo, DisplayConfigPathTargetInfo, DisplayConfigSourceMode,
    DisplayConfigVideoSignalInfo, Hotkey, Luid, MonotonicClock, ParentWatcher, PointL, PowerEvent,
    PowerObserver, SystemMonotonicClock, Win32CcdApi, Win32Hotkey, Win32ParentWatcher,
    Win32PowerObserver,
};
pub use payload::{
    payload_present, payload_present_in, resolve as resolve_payload, validate as validate_payload,
    ResolvedPayload,
};
pub use planner::{DisplayPlanner, ValidatePlanResult};
pub use process::ProcessLaunch;
pub use recovery::{RecoveryOptions, RecoverySession};
pub use screen_list::{AuxiliaryInstallItem, ScreenItem, ScreenListBuilder};
pub use session::{
    append_rotated_log, ArmFile, ConfirmedState, HeartbeatFile, IntentFile, JsonUtil,
    OpenSessionRelease, ReadyFile, ReleaseFile, ResultFile, ScreenIdentityDto, SessionLog,
    SessionPaths, VddRequestFile, WantedState, DEFAULT_LOG_MAX_BYTES,
};
pub use topology::{struct_bytes, DeactivateResult, PathOps, TopologyBlob};
pub use vdd_mode::{
    resolve_vdd_resolution, resolve_vdd_resolution_with_dpi, BundledVddSettings,
    VddResolutionChoice, VddResolutionRequest, VDD_MODE_PRESETS, VDD_REFRESH_RATES,
};

#[cfg(test)]
mod tests;
