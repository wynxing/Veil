//! 升级前让交互会话完成恢复。旧版卸载始终使用原始 MSI 的恢复门禁。
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::time::Duration;
use veil_engine::{CcdApi, CcdConstants, OpenSessionRelease, Win32CcdApi};
use windows_sys::Win32::Foundation::ERROR_NO_MORE_ITEMS;
use windows_sys::Win32::System::ApplicationInstallationAndServicing::MsiEnumRelatedProductsW;

pub fn check_upgrade() -> Result<(), String> {
    veil_engine::maintenance::require_single_interactive_session()?;
    OpenSessionRelease::request_all_and_wait(Duration::from_secs(20))
        .map_err(|err| err.to_string())?;
    if Win32CcdApi
        .query_snapshot(CcdConstants::QUERY_FLAGS)?
        .active_physical()
        .next()
        .is_none()
    {
        return Err("未确认物理输出，停止升级。".into());
    }
    Ok(())
}

const UPGRADE_CODE: &str = "{9E2C1A0B-4D7E-4C3A-9B11-7F0D2A91E001}";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn retire_old_products() -> Result<(), String> {
    let mut last = None;
    let products = related_products()?;
    if products.is_empty() {
        return Ok(());
    }
    check_upgrade()?;
    let _guard = veil_engine::maintenance::OperationLock::named(r"Local\Veil")
        .map_err(|_| "请先从托盘退出 Veil，再升级。".to_string())?;
    for product in products {
        match retire_product(&product) {
            Ok(()) => {}
            Err(e) => last = Some(format!("{product}: {e}")),
        }
    }
    match last {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

fn related_products() -> Result<Vec<String>, String> {
    let upgrade = wide(UPGRADE_CODE);
    let mut products = Vec::new();
    for index in 0..32 {
        let mut buf = [0u16; 40];
        let rc = unsafe { MsiEnumRelatedProductsW(upgrade.as_ptr(), 0, index, buf.as_mut_ptr()) };
        if rc == ERROR_NO_MORE_ITEMS {
            break;
        }
        if rc != 0 {
            return Err(format!("无法确认旧版安装状态：{rc}"));
        }
        products.push(from_wide_z(&buf));
    }
    Ok(products)
}

fn retire_product(product: &str) -> Result<(), String> {
    let log = std::env::temp_dir().join("Veil-retire-old.msi.log");
    let status = Command::new("msiexec")
        .args([
            "/x",
            product,
            "/qn",
            "REBOOT=ReallySuppress",
            "/l*v",
            &log.to_string_lossy(),
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("无法启动 msiexec：{e}"))?;
    if !status.success() {
        return Err(format!(
            "卸载旧版失败：{}，日志 {}",
            status.code().unwrap_or(-1),
            log.display()
        ));
    }
    Ok(())
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn from_wide_z(buf: &[u16]) -> String {
    String::from_utf16_lossy(&buf[..buf.iter().position(|v| *v == 0).unwrap_or(buf.len())])
}
