use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use veil_engine::driver_policy::{
    installation_result, plan_enable_driver, plan_install_driver, EnableDriverPlan,
    InstallDriverPlan,
};
use veil_engine::{BundledVddSettings, CcdApi, CcdConstants, JsonUtil, Win32CcdApi};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Disable_DevNode, CM_Enable_DevNode, CM_Get_DevNode_Status, CM_Locate_DevNodeW,
    CM_DISABLE_PERSIST, CM_PROB_DISABLED, CR_REMOVE_VETOED,
};
mod retire;

const HARDWARE_ID: &str = CcdConstants::BUNDLED_HARDWARE_ID;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let verb = args.first().map(String::as_str).unwrap_or("status");
    if verb == "--help" || verb == "-h" {
        eprintln!(
            "Veil.DriverHelper status|enable|disable|install-driver|uninstall-driver|sweep-sessions|retire-old"
        );
        std::process::exit(0);
    }
    let code = match verb {
        "validate-install-path" => match args.get(1) {
            Some(path) => validate_install_path(Path::new(path)),
            None => 2,
        },
        "restore-displays" => match args
            .get(1)
            .map(PathBuf::from)
            .ok_or_else(|| "restore-displays 缺少安装目录中的 Veil.App.exe 路径。".to_string())
            .and_then(|app| {
                if app
                    .file_name()
                    .is_none_or(|name| !name.to_string_lossy().eq_ignore_ascii_case("Veil.App.exe"))
                {
                    return Err("restore-displays 收到无效的主程序路径。".into());
                }
                veil_engine::maintenance::restore_in_user_session(&app)
            }) {
            Ok(code) => code,
            Err(e) => {
                helper_log(&e);
                1
            }
        },
        "sweep-sessions" => sweep_sessions(),
        "check-upgrade" => match retire::check_upgrade() {
            Ok(()) => 0,
            Err(err) => {
                helper_log(&err);
                1
            }
        },
        "retire-old" => {
            if args
                .get(1)
                .is_none_or(|app| validate_install_path(Path::new(app)) != 0)
            {
                helper_log("安装目录检查失败，未卸载旧版。");
                std::process::exit(2);
            }
            match retire::retire_old_products() {
                Ok(()) => 0,
                Err(e) => {
                    helper_log(&e);
                    1
                }
            }
        }
        "begin-maintenance" => maintenance(true),
        "end-maintenance" => maintenance(false),
        "status" => status(),
        "enable" => enable_all(),
        "disable" => disable_all(),
        "install-driver" => install_driver(false),
        "install-msi" => install_driver(true),
        "rollback-msi" => rollback_msi(),
        "commit-msi" => {
            let _ = std::fs::remove_file(rollback_path());
            0
        }
        "uninstall-driver" => uninstall_driver(),
        _ => {
            eprintln!("unknown verb {verb}");
            2
        }
    };
    std::process::exit(code);
}

fn status() -> i32 {
    let ids = match find_instance_ids() {
        Ok(ids) => ids,
        Err(e) => {
            helper_log(&e);
            return 2;
        }
    };
    println!(
        "{}",
        serde_json::json!({
            "hardwareId": HARDWARE_ID,
            "instances": ids,
            "installed": !ids.is_empty(),
        })
    );
    0
}

fn sweep_sessions() -> i32 {
    let mut roots = vec![veil_engine::SessionPaths::root()];
    match veil_engine::maintenance::interactive_user_veil_dir() {
        Ok(user) => {
            if !roots.iter().any(|root| root == &user) {
                roots.push(user);
            }
        }
        Err(e) => helper_log(&e),
    }
    for root in roots {
        if let Err(e) = veil_engine::OpenSessionRelease::sweep_concluded(&root) {
            helper_log(&e);
            return 1;
        }
    }
    0
}

fn maintenance(active: bool) -> i32 {
    match veil_engine::maintenance::set_active(active) {
        Ok(()) => 0,
        Err(e) => {
            helper_log(&e);
            2
        }
    }
}

fn ownership_path() -> PathBuf {
    veil_engine::payload::current_exe_dir().join("owned-devices.json")
}

fn validate_install_path(path: &Path) -> i32 {
    if path
        .file_name()
        .is_none_or(|name| !name.to_string_lossy().eq_ignore_ascii_case("Veil.App.exe"))
    {
        helper_log("安装目录检查收到无效的主程序路径。");
        return 2;
    }
    let Some(install_dir) = path.parent() else {
        return 2;
    };
    let powershell =
        PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into()))
            .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let result = std::process::Command::new(powershell)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            include_str!("../install_path_check.ps1"),
        ])
        .env("VEIL_INSTALL_DIR", install_dir)
        .output();
    match result {
        Ok(output) if output.status.success() => 0,
        Ok(output) => {
            helper_log(&String::from_utf8_lossy(&output.stderr));
            2
        }
        Err(error) => {
            helper_log(&format!("无法检查安装路径：{error}"));
            2
        }
    }
}

fn owned_ids() -> Result<Vec<String>, String> {
    let path = ownership_path();
    if !path.exists() {
        return Ok(vec![]);
    }
    veil_engine::JsonUtil::read(path)
}
fn checked_owned_ids() -> Result<Vec<String>, String> {
    let owned = owned_ids()?;
    let current = find_instance_ids()?;
    Ok(owned
        .into_iter()
        .filter(|id| current.iter().any(|c| c.eq_ignore_ascii_case(id)))
        .collect())
}
fn rollback_path() -> PathBuf {
    ownership_path().with_file_name("rollback-created.json")
}
struct InstallError(i32, String);
impl From<String> for InstallError {
    fn from(detail: String) -> Self {
        Self(2, detail)
    }
}
fn install_driver(msi: bool) -> i32 {
    let failure = ownership_path().with_file_name("install-error.json");
    match install_driver_inner(msi) {
        Ok(()) => {
            let _ = std::fs::remove_file(failure);
            0
        }
        Err(InstallError(code, detail)) => {
            helper_log(&detail);
            let _ = JsonUtil::write_atomic(failure, &code);
            code
        }
    }
}
fn rollback_msi() -> i32 {
    let _ = std::fs::remove_file(ownership_path().with_file_name("install-error.json"));
    let path = rollback_path();
    if !path.exists() {
        return 0;
    }
    let Ok(created) = JsonUtil::read::<Vec<String>>(&path) else {
        return 2;
    };
    let Ok(current) = checked_owned_ids() else {
        return 2;
    };
    let ids: Vec<_> = current
        .into_iter()
        .filter(|id| created.contains(id))
        .collect();
    let rc = remove_instances(&ids);
    if rc == 0 {
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(ownership_path());
    }
    rc
}
fn install_driver_inner(msi: bool) -> Result<(), InstallError> {
    use veil_engine::driver_policy::{DEVICE_MISSING, DISABLE_FAILED, SETTINGS_FAILED};
    if msi {
        JsonUtil::write_atomic(rollback_path(), &Vec::<String>::new())?;
    }
    let _guard = if msi {
        veil_engine::maintenance::OperationLock::acquire()?
    } else {
        veil_engine::maintenance::OperationLock::for_keep_off()?
    };
    let before = find_instance_ids()?;
    let payload = veil_engine::resolve_payload()
        .ok_or_else(|| "缺少已校验的辅助虚拟输出驱动包，拒绝安装。".to_string())?;
    veil_engine::validate_payload(&payload)?;
    let created = BundledVddSettings::write_requested(&[
        &payload.vdd_dir.to_string_lossy(),
        BundledVddSettings::DRIVER_READS_DIRECTORY,
    ])
    .map_err(|err| InstallError(SETTINGS_FAILED, err))?;
    match plan_install_driver(&before) {
        InstallDriverPlan::Adopt(ids) => {
            JsonUtil::write_atomic(ownership_path(), &ids)?;
            Ok(())
        }
        InstallDriverPlan::CreateDevice => {
            let rc = run(
                &payload.nefcon,
                &format!(
                    "install \"{}\" {HARDWARE_ID} --no-duplicates",
                    payload.vdd_dir.join("MttVDD.inf").display()
                ),
            );
            helper_log(&format!("install-driver install={rc}"));
            let mut ids = Vec::new();
            let mut ready = false;
            for _ in 0..40 {
                std::thread::sleep(std::time::Duration::from_millis(250));
                match find_instance_ids() {
                    Ok(found) => ids = found,
                    Err(err) => {
                        helper_log(&err);
                        continue;
                    }
                }
                if !ids.is_empty() && ids.iter().all(|id| device_ready(id)) {
                    ready = true;
                    break;
                }
            }
            if let Err(err) = JsonUtil::write_atomic(ownership_path(), &ids).and_then(|_| {
                if msi {
                    JsonUtil::write_atomic(rollback_path(), &ids)
                } else {
                    Ok(())
                }
            }) {
                if remove_instances(&ids) == 0 {
                    BundledVddSettings::rollback_created(&created);
                }
                return Err(err.into());
            }
            let disable_rc = ids.iter().fold(0, |rc, id| rc | change_state(id, false));
            let result = installation_result(rc, disable_rc, ids.len()).and_then(|_| {
                if ready {
                    Ok(())
                } else {
                    Err("辅助设备未在时限内就绪。".to_string())
                }
            });
            if let Err(error) = result {
                let cleanup = remove_instances(&ids);
                helper_log(&format!("install cleanup rc={cleanup}"));
                if cleanup == 0 {
                    let _ = std::fs::remove_file(ownership_path());
                    BundledVddSettings::rollback_created(&created);
                }
                let code = if rc != 0 {
                    2
                } else if ids.is_empty() || !ready {
                    DEVICE_MISSING
                } else {
                    DISABLE_FAILED
                };
                return Err(InstallError(code, error));
            }
            Ok(())
        }
    }
}
fn device_ready(id: &str) -> bool {
    let mut node = 0;
    let mut flags = 0;
    let mut problem = 0;
    unsafe {
        CM_Locate_DevNodeW(&mut node, to_wide(id).as_ptr(), 0) == 0
            && CM_Get_DevNode_Status(&mut flags, &mut problem, node, 0) == 0
            && (problem == CM_PROB_DISABLED
                || flags & windows_sys::Win32::Devices::DeviceAndDriverInstallation::DN_STARTED
                    != 0)
    }
}

fn remove_instances(ids: &[String]) -> i32 {
    let pnputil = PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into()))
        .join("System32")
        .join("pnputil.exe");
    ids.iter().fold(0, |rc, id| {
        rc | run(&pnputil, &format!("/remove-device \"{id}\""))
    })
}
fn uninstall_driver() -> i32 {
    let _ = std::fs::remove_file(ownership_path().with_file_name("install-error.json"));
    let _ = std::fs::remove_file(rollback_path());
    if !ownership_path().exists() {
        return 0;
    }
    let ids = match checked_owned_ids() {
        Ok(ids) => ids,
        Err(e) => {
            helper_log(&e);
            return 2;
        }
    };
    let rc = ids.iter().fold(0, |rc, id| rc | change_state(id, false));
    if rc != 0 {
        return rc;
    }
    let rc = remove_instances(&ids);
    if rc == 0 {
        let _ = std::fs::remove_file(ownership_path());
        BundledVddSettings::try_remove_owned_file(BundledVddSettings::DRIVER_READS_DIRECTORY);
    }
    rc
}
fn write_requested_settings() -> Result<(), String> {
    let mut directories = Vec::new();
    if let Some(payload) = veil_engine::resolve_payload() {
        directories.push(payload.vdd_dir.to_string_lossy().into_owned());
    }
    directories.push(BundledVddSettings::DRIVER_READS_DIRECTORY.to_string());
    let refs: Vec<&str> = directories.iter().map(String::as_str).collect();
    BundledVddSettings::write_requested(&refs).map(|_| ())
}

fn enable_all() -> i32 {
    let _guard = match veil_engine::maintenance::OperationLock::for_keep_off() {
        Ok(g) => g,
        Err(e) => {
            helper_log(&e);
            return 2;
        }
    };
    let owned = match owned_ids() {
        Ok(ids) => ids,
        Err(e) => {
            helper_log(&e);
            return 2;
        }
    };
    let current = match find_instance_ids() {
        Ok(ids) => ids,
        Err(e) => {
            helper_log(&e);
            return 2;
        }
    };
    let ids = match plan_enable_driver(&owned, &current) {
        EnableDriverPlan::Enable(ids) => ids,
        EnableDriverPlan::AdoptThenEnable(ids) => {
            if let Err(e) = JsonUtil::write_atomic(ownership_path(), &ids) {
                helper_log(&e);
                return 2;
            }
            ids
        }
        EnableDriverPlan::Nothing => {
            helper_log("没有可启用的辅助虚拟输出设备。");
            return 2;
        }
    };
    if let Err(error) = write_requested_settings() {
        helper_log(&error);
        return 2;
    }
    let rc = ids.iter().fold(0, |rc, id| rc | change_state(id, true));
    if rc == 0 {
        let _ = std::fs::remove_file(ownership_path().with_file_name("install-error.json"));
    }
    rc
}
fn disable_all() -> i32 {
    // Recheck after the UAC round trip, immediately before changing device state.
    match Win32CcdApi.query_snapshot(CcdConstants::QUERY_FLAGS) {
        Ok(snapshot) if snapshot.active_physical().next().is_some() => {}
        _ => {
            helper_log("未确认活动物理输出，保留辅助 VDD。");
            return 2;
        }
    }
    let ids = match checked_owned_ids() {
        Ok(ids) => ids,
        Err(e) => {
            helper_log(&e);
            return 2;
        }
    };
    ids.iter().fold(0, |rc, id| rc | change_state(id, false))
}

fn change_state(instance_id: &str, enable: bool) -> i32 {
    helper_log(&format!(
        "device-change-start instance={instance_id} enable={enable}"
    ));
    let wide = to_wide(instance_id);
    let mut dev_inst = 0u32;
    let locate = unsafe { CM_Locate_DevNodeW(&mut dev_inst, wide.as_ptr(), 0) };
    if locate != 0 {
        helper_log(&format!(
            "device-change-end instance={instance_id} locateRc={locate}"
        ));
        eprintln!("CM_Locate_DevNode {instance_id} -> {locate}");
        return 1;
    }
    let mut status = 0;
    let mut problem = 0;
    if !enable
        && unsafe { CM_Get_DevNode_Status(&mut status, &mut problem, dev_inst, 0) } == 0
        && problem == CM_PROB_DISABLED
    {
        helper_log("设备已经禁用。");
        return 0;
    }
    let mut rc = if enable {
        unsafe { CM_Enable_DevNode(dev_inst, 0) }
    } else {
        unsafe { CM_Disable_DevNode(dev_inst, CM_DISABLE_PERSIST) }
    };
    if !enable {
        for delay in [300, 600, 1200, 1800] {
            if rc != CR_REMOVE_VETOED {
                break;
            }
            helper_log(&format!("disable veto configRet={rc} retry_ms={delay}"));
            std::thread::sleep(std::time::Duration::from_millis(delay));
            rc = unsafe { CM_Disable_DevNode(dev_inst, CM_DISABLE_PERSIST) };
        }
    }
    helper_log(&format!(
        "device-change-end instance={instance_id} enable={enable} configRet={rc}"
    ));
    if rc != 0 {
        eprintln!(
            "{} {instance_id} -> {rc}",
            if enable { "enable" } else { "disable" }
        );
        return 1;
    }
    0
}

fn find_instance_ids() -> Result<Vec<String>, String> {
    veil_engine::enumerate_bundled_instances()
}

fn run(file: &Path, args: &str) -> i32 {
    let status = std::process::Command::new(file)
        .args(split_args(args))
        .status();
    match status {
        Ok(s) => s.code().unwrap_or(1),
        Err(_) => 1,
    }
}

fn split_args(args: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;
    for c in args.chars() {
        match c {
            '"' => in_quote = !in_quote,
            ' ' if !in_quote => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn helper_log(line: &str) {
    let paths = [
        std::env::temp_dir().join("Veil-driver-helper.log"),
        PathBuf::from(r"C:\ProgramData\Veil\driver-helper.log"),
    ];
    for path in paths {
        veil_engine::append_rotated_log(&path, line, veil_engine::DEFAULT_LOG_MAX_BYTES);
    }
    eprintln!("{line}");
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}
