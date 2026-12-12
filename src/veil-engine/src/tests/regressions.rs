//! Veil 1.1.1 恢复和安装审查的回归用例。
//! 所有拓扑、设备操作、热键和时钟均使用模拟对象。临时文件由测试夹具管理。
use super::support::*;
use crate::fakes::{self, SharedClock, SharedParent};
use crate::*;
use std::{cell::RefCell, rc::Rc, time::Duration};

#[test]
fn cleanup_zero_must_verify_path() {
    let (mut co, ccd, dir, calls) = owned_fixture(vec![0], false);
    let temp = TempSession(dir.borrow().clone().into());
    let mut r = complete_result();
    r.reason = "hotkey".into();
    JsonUtil::write_atomic(SessionPaths::result(&temp.0), &r).unwrap();
    co.poll();
    assert!(calls.borrow().iter().any(|s| s == "disable"));
    assert!(ccd
        .query_snapshot(CcdConstants::QUERY_FLAGS)
        .unwrap()
        .has_active_bundled_vdd());
    assert!(co.has_session(), "MTT 仍活动时已放弃清理上下文");
}

#[test]
fn hotkey_cleanup_error_should_alert() {
    let (mut co, _, dir, _) = owned_coordinator(1223);
    let temp = TempSession(dir.borrow().clone().into());
    let mut r = complete_result();
    r.reason = "hotkey".into();
    JsonUtil::write_atomic(SessionPaths::result(&temp.0), &r).unwrap();
    co.poll();
    assert!(co.recovery_block_reason().is_some());
    assert!(co.take_should_show_panel(), "清理失败未请求显示面板");
}

#[test]
fn no_session_virtual_only_should_not_claim_success() {
    let ccd = internal_plus_vdd();
    ccd.deactivate_path(0);
    let hooks = coord_hooks(
        Default::default(),
        Default::default(),
        true,
        false,
        None,
        Duration::ZERO,
    );
    let mut co = RecoveryCoordinator::new(Box::new(ccd.clone()), hooks);
    assert!(ccd
        .query_snapshot(CcdConstants::QUERY_FLAGS)
        .unwrap()
        .active_physical()
        .next()
        .is_none());
    let outcome = co.restore_all_and_wait(Duration::ZERO);
    assert!(outcome.is_err(), "当前返回 {outcome:?}");
}

#[test]
fn crash_must_alert_when_hidden() {
    let ccd = dual_physical();
    let dir = Rc::new(RefCell::new(String::new()));
    let hooks = coord_hooks(
        dir.clone(),
        Default::default(),
        true,
        false,
        None,
        Duration::ZERO,
    );
    let mut co = RecoveryCoordinator::new(Box::new(ccd.clone()), hooks);
    assert!(co.keep_off(ccd.rows()[0].identity()).is_none());
    let _temp = TempSession(dir.borrow().clone().into());
    co.poll();
    assert!(co.recovery_block_reason().is_some());
    assert!(
        co.take_should_show_panel(),
        "恢复进程意外退出后未请求显示面板"
    );
}

#[test]
fn lost_safe_target_must_not_leave_unrelated_virtual_as_only_output() {
    let temp = TempSession::new();
    let ccd = dual_physical();
    save_topology(&temp.0, &ccd);
    let mut s = arm_with_intent(
        &temp.0,
        ccd.clone(),
        Rc::new(SharedParent::new()),
        Rc::new(SharedClock::new(0.)),
        false,
    );
    let third = fakes::row_simple(PathRole::Virtual, 3, "Other Virtual", "other");
    let _guard = override_bundled_instances(vec![]);
    assert!(!third.is_bundled_vdd());
    ccd.set_paths_rows(vec![fakes::path_default(false, 3)], vec![third]);
    s.tick();
    let h: HeartbeatFile = JsonUtil::read(SessionPaths::heartbeat(&temp.0)).unwrap();
    assert_ne!(
        h.state,
        crate::session::RecoveryState::Holding,
        "仍在保持关闭 {:?}",
        h.detail
    );
}

#[test]
fn source_mode_without_virtual_flag_uses_full_index() {
    let mut p = fakes::path(false, true, 2, 1, 1);
    p.flags = CcdConstants::DISPLAYCONFIG_PATH_ACTIVE;
    let modes = [0, 2].map(|id| DisplayConfigModeInfo {
        info_type: 1,
        id,
        adapter_id: p.source_info.adapter_id,
        ..Default::default()
    });
    assert_eq!(PathOps::source_mode_index(&p, &modes), Some(1));
}

#[test]
fn multi_monitor_translation_keeps_spacing() {
    let paths = [0, 1].map(|i| fakes::path(false, true, i, (i << 16) | 65535, 1));
    let modes = [(0, 1920), (1, 3840)].map(|(id, x)| {
        let mut m = DisplayConfigModeInfo {
            info_type: 1,
            id,
            adapter_id: paths[id as usize].source_info.adapter_id,
            ..Default::default()
        };
        let sm = DisplayConfigSourceMode {
            width: 1920,
            height: 1080,
            position: PointL { x, y: 0 },
            ..Default::default()
        };
        m.set_source_mode(sm);
        m
    });
    let (after, _) = PathOps::move_remaining_to_origin(&paths, &modes);
    assert_eq!(
        after[1].source_mode().position.x - after[0].source_mode().position.x,
        1920
    );
}

#[test]
fn xml_error_should_restore_both_directories() {
    let temp = TempSession::new();
    let a = temp.0.join("local");
    let b = temp.0.join("shared");
    let p = a.join(BundledVddSettings::FILE_NAME);
    BundledVddSettings::write_xml(&[a.to_str().unwrap()]).unwrap();
    let before = std::fs::read(&p).unwrap();
    std::fs::create_dir(&b).unwrap();
    std::fs::write(b.join(BundledVddSettings::FILE_NAME), "custom").unwrap();
    assert!(BundledVddSettings::write_resolution(
        &[a.to_str().unwrap(), b.to_str().unwrap()],
        2560,
        1440
    )
    .is_err());
    assert!(
        std::fs::read(&p).unwrap() == before,
        "第二个目录存在冲突时第一个配置已被改写"
    );
}

#[test]
fn stale_capture_should_not_leave_permanent_pending() {
    let temp = TempSession::new();
    let ccd = dual_physical();
    save_topology(&temp.0, &ccd);
    ccd.capture(CcdConstants::QUERY_FLAGS).unwrap();
    ccd.set_stale_captures(5);
    let mut s = arm_with_intent(
        &temp.0,
        ccd.clone(),
        Rc::new(SharedParent::new()),
        Rc::new(SharedClock::new(0.)),
        false,
    );
    for _ in 0..20 {
        s.tick();
    }
    let h: HeartbeatFile = JsonUtil::read(SessionPaths::heartbeat(&temp.0)).unwrap();
    assert!(!ccd.rows()[0].active);
    assert_eq!(
        h.screens
            .iter()
            .find(|r| r.target_id == 1)
            .unwrap()
            .confirmed,
        ConfirmedState::Off
    );
}

#[test]
fn gap_during_wait_must_stop_without_reclosing() {
    let d = TempSession::new();
    let c = internal_plus_vdd();
    c.deactivate_path(1);
    save_topology(&d.0, &c);
    let clock = Rc::new(SharedClock::new(0.));
    let mut s = arm_with_intent(
        &d.0,
        c.clone(),
        Rc::new(SharedParent::new()),
        clock.clone(),
        true,
    );
    assert!(SessionPaths::vdd_request(&d.0).exists());
    c.activate_path(1);
    clock.set(5.);
    s.tick();
    assert!(c.rows()[0].active, "间隙 5 秒后仍关停了物理屏");
}

#[test]
fn missing_resume_should_still_use_gap_fallback() {
    let d = TempSession::new();
    let c = dual_physical();
    save_topology(&d.0, &c);
    let p = Rc::new(fakes::FakePower::new());
    let clock = Rc::new(SharedClock::new(0.));
    let mut o = options(
        d.0.clone(),
        c.clone(),
        fakes::FakeHotkey::new(),
        11,
        Rc::new(SharedParent::new()),
        clock.clone(),
    );
    o.power = Box::new(p.clone());
    let mut s = RecoverySession::new(o);
    s.start();
    JsonUtil::write_atomic(SessionPaths::arm(&d.0), &ArmFile { pid: 11 }).unwrap();
    s.tick();
    write_keep_internal_off(&d.0, false);
    s.tick();
    p.push(PowerEvent::Suspending);
    s.tick();
    clock.set(60.);
    for _ in 0..20 {
        s.tick();
    }
    assert!(
        s.exited && c.rows()[0].active,
        "遗漏唤醒通知后没有按间隙恢复"
    );
}

#[test]
fn delayed_enable_must_not_be_sent_after_release() {
    let (mut co, _, dir, calls) = owned_coordinator(0);
    let d = TempSession(dir.borrow().clone().into());
    JsonUtil::write_atomic(
        SessionPaths::vdd_request(&d.0),
        &VddRequestFile {
            at: 1.,
            reason: "reapply".into(),
        },
    )
    .unwrap();
    calls.borrow_mut().clear();
    assert!(co.restore_all().is_none());
    assert!(SessionPaths::release(&d.0).exists());
    co.poll();
    assert!(
        calls.borrow().is_empty(),
        "请求恢复后仍启动了 {:?}",
        calls.borrow()
    );
}

#[test]
fn apply_error_rolled_back_should_alert() {
    let (mut co, _, dir, _) = owned_coordinator(0);
    let d = TempSession(dir.borrow().clone().into());
    let mut r = complete_result();
    r.reason = "error".into();
    r.error = Some("APPLY failed".into());
    r.ok = false;
    JsonUtil::write_atomic(SessionPaths::result(&d.0), &r).unwrap();
    co.poll();
    assert!(co.take_should_show_panel(), "关屏失败没有请求显示面板");
}

#[test]
fn unknown_identity_should_not_count_as_physical() {
    assert_ne!(
        Roles::classify(false, false, "", "", "", ""),
        PathRole::External
    );
}

#[test]
fn hotkey_during_second_enable_should_end_the_request() {
    // 用回调控制先后次序。第一次 enable 返回前先交给恢复进程处理热键。所有模拟助手调用均成功。
    let ccd = dual_physical();
    let starts = Rc::new(RefCell::new(Vec::<TempSession>::new()));
    let worker = Rc::new(RefCell::new(None::<RecoverySession>));
    let key = Rc::new(RefCell::new(fakes::FakeHotkey::new()));
    let mut hooks = coord_hooks(
        Default::default(),
        Default::default(),
        true,
        true,
        Some(true),
        Duration::from_secs(2),
    );
    let (sessions, hw, runner, hotkey) = (starts.clone(), ccd.clone(), worker.clone(), key.clone());
    hooks.start_recovery = Box::new(move |dir, _| {
        sessions.borrow_mut().push(TempSession(dir.into()));
        let pid = 4241 + sessions.borrow().len() as i32;
        let mut recovery = RecoverySession::new(options_ex(
            dir.into(),
            hw.clone(),
            Box::new(fakes::RcHotkey(hotkey.clone())),
            pid,
            Rc::new(SharedParent::new()),
            Rc::new(SharedClock::new(0.)),
            20.,
        ));
        recovery.start();
        *runner.borrow_mut() = Some(recovery);
        pid
    });
    let calls = Rc::new(RefCell::new(Vec::new()));
    let log = calls.clone();
    let (hw, runner, hotkey) = (ccd.clone(), worker.clone(), key.clone());
    hooks.run_driver_helper = Box::new(move |verb| {
        log.borrow_mut().push(verb.to_string());
        if verb == "enable" {
            if !runner.borrow().as_ref().unwrap().exited && hw.rows().len() == 2 {
                hotkey.borrow_mut().pressed = true;
                runner.borrow_mut().as_mut().unwrap().tick();
                assert_eq!(runner.borrow().as_ref().unwrap().result.reason, "hotkey");
                assert!(hw.rows().iter().all(|r| r.active));
                let mut paths = hw.paths();
                let mut rows = hw.rows();
                paths.push(fakes::path_default(false, 3));
                rows.push(bundled_vdd_row(3));
                hw.set_paths_rows(paths, rows);
            } else {
                hw.activate_path(2);
            }
        } else if verb == "disable" {
            hw.deactivate_path(2);
        }
        0
    });
    let mut co = RecoveryCoordinator::new(Box::new(ccd.clone()), hooks);
    let ids = ccd.rows();
    assert!(co.keep_off(ids[0].identity()).is_none());
    worker.borrow_mut().as_mut().unwrap().tick();
    worker.borrow_mut().as_mut().unwrap().tick();
    assert!(!ccd.rows()[0].active);
    let second = co.keep_off(ids[1].identity());
    for _ in 0..5 {
        worker.borrow_mut().as_mut().unwrap().tick();
        co.poll();
    }
    assert_eq!(&*calls.borrow(), &["enable", "disable"]);
    assert_eq!(starts.borrow().len(), 1);
    let on = ccd
        .rows()
        .iter()
        .filter(|r| r.is_physical() && r.active)
        .count();
    assert_eq!(
        on,
        2,
        "热键恢复两屏后剩余活动物理屏 {on}，累计启动恢复进程 {} 次，第二次关屏返回 {second:?}",
        starts.borrow().len()
    );
}

#[test]
fn physical_screen_allows_idle_restore_and_exit() {
    let hooks = coord_hooks(
        Default::default(),
        Default::default(),
        true,
        false,
        None,
        Duration::ZERO,
    );
    let mut co = RecoveryCoordinator::new(Box::new(dual_physical()), hooks);
    assert!(co.restore_all_and_wait(Duration::ZERO).is_ok());
}

#[test]
fn hotkey_cleanup_success_confirms_removal_without_reopening() {
    let (mut co, ccd, dir, _) = owned_coordinator(0);
    let temp = TempSession(dir.borrow().clone().into());
    let mut result = complete_result();
    result.reason = "hotkey".into();
    result.ok = true;
    JsonUtil::write_atomic(SessionPaths::result(&temp.0), &result).unwrap();
    co.poll();
    assert!(!co.has_session());
    assert!(!co.take_should_show_panel());
    assert!(!ccd.rows()[1].active);
}
