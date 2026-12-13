use crate::fakes;
use crate::native::{CcdConstants, DisplayConfigModeInfo, DisplayConfigSourceMode, PointL};
use crate::{
    resolve_vdd_resolution, resolve_vdd_resolution_with_dpi, BundledVddSettings, CcdApi, CcdFrame,
    DisplaySnapshot, PathRole, ScreenIdentity, VddResolutionChoice, VDD_MODE_PRESETS,
    VDD_REFRESH_RATES,
};

fn uuid_like() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

fn source_mode_info(width: u32, height: u32, x: i32, y: i32) -> DisplayConfigModeInfo {
    let mut mode = DisplayConfigModeInfo {
        info_type: CcdConstants::DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE,
        ..DisplayConfigModeInfo::default()
    };
    mode.set_source_mode(DisplayConfigSourceMode {
        width,
        height,
        pixel_format: 0,
        position: PointL { x, y },
    });
    mode
}

fn physical_frame(modes: &[(u32, u32, u32, i32, i32)]) -> (CcdFrame, Vec<ScreenIdentity>) {
    let mut rows = Vec::new();
    let mut paths = Vec::new();
    let mut mode_infos = Vec::new();
    let mut ids = Vec::new();
    for (index, (target, width, height, x, y)) in modes.iter().copied().enumerate() {
        let row = fakes::row_simple(
            PathRole::External,
            target,
            &format!("Panel{target}"),
            &format!(r"\\?\DISPLAY#CMN{target}#1"),
        );
        ids.push(row.identity());
        rows.push(row);
        paths.push(fakes::path(
            false,
            true,
            target,
            ((index as u32) << 16) | 0xFFFF,
            1,
        ));
        mode_infos.push(source_mode_info(width, height, x, y));
    }
    (
        CcdFrame {
            paths,
            modes: mode_infos,
            snapshot: DisplaySnapshot::new(rows, 0),
        },
        ids,
    )
}

#[test]
fn xml_for_exposes_primary_plus_presets_and_refresh_rates_up_to_300() {
    assert_eq!(
        BundledVddSettings::xml_for(1920, 1200),
        BundledVddSettings::default_xml()
    );
    assert_eq!(VDD_REFRESH_RATES, &[60, 120, 144, 165, 240, 300]);

    let preset_xml = BundledVddSettings::xml_for(2560, 1440);
    assert!(preset_xml.contains("<resolutions><resolution><width>2560</width><height>1440</height><refresh_rate>60</refresh_rate></resolution>"));
    assert_eq!(
        preset_xml.matches("<resolution>").count(),
        VDD_MODE_PRESETS.len()
    );
    for &(w, h) in VDD_MODE_PRESETS {
        assert!(preset_xml.contains(&format!("<width>{w}</width><height>{h}</height>")));
    }
    for &rate in VDD_REFRESH_RATES {
        assert!(preset_xml.contains(&format!("<g_refresh_rate>{rate}</g_refresh_rate>")));
    }
    assert!(BundledVddSettings::owns_text(&preset_xml));

    let custom_xml = BundledVddSettings::xml_for(2880, 1800);
    assert!(custom_xml.contains("<resolutions><resolution><width>2880</width><height>1800</height><refresh_rate>60</refresh_rate></resolution>"));
    assert_eq!(
        custom_xml.matches("<resolution>").count(),
        VDD_MODE_PRESETS.len() + 1
    );
    assert!(BundledVddSettings::owns_text(&custom_xml));

    // Out-of-range dimensions fall back cleanly to 1920x1200 primary + presets.
    assert_eq!(
        BundledVddSettings::xml_for(100, 100),
        BundledVddSettings::default_xml()
    );
}

#[test]
fn owns_text_accepts_legacy_single_resolution_xml_and_rejects_foreign_edits() {
    let legacy = r#"<?xml version="1.0" encoding="utf-8"?>
<vdd_settings>
  <monitors><count>1</count></monitors>
  <gpu><friendlyname>default</friendlyname></gpu>
  <global><g_refresh_rate>60</g_refresh_rate></global>
  <resolutions><resolution><width>2560</width><height>1440</height><refresh_rate>60</refresh_rate></resolution></resolutions>
  <options><CustomEdid>false</CustomEdid><PreventSpoof>false</PreventSpoof><EdidCeaOverride>false</EdidCeaOverride><HardwareCursor>true</HardwareCursor><SDR10bit>false</SDR10bit><HDRPlus>false</HDRPlus><logging>false</logging><debuglogging>false</debuglogging></options>
</vdd_settings>"#;
    assert!(BundledVddSettings::owns_text(legacy));

    assert!(!BundledVddSettings::owns_text(
        "<vdd_settings>foreign</vdd_settings>"
    ));
    let edited = BundledVddSettings::xml_for(2560, 1440).replace(
        "<g_refresh_rate>300</g_refresh_rate>",
        "<g_refresh_rate>360</g_refresh_rate>",
    );
    assert!(!BundledVddSettings::owns_text(&edited));
}

#[test]
fn write_resolution_replaces_owned_and_legacy_xml_but_keeps_foreign_files() {
    let root = std::env::temp_dir().join(format!("veil-vdd-resolution-{}", uuid_like()));
    let owned = root.join("owned");
    let foreign_dir = root.join("foreign");
    let _ = std::fs::remove_dir_all(&root);
    BundledVddSettings::write_xml(&[&owned.to_string_lossy()]).unwrap();
    let created =
        BundledVddSettings::write_resolution(&[&owned.to_string_lossy()], 2880, 1800).unwrap();
    assert!(created.is_empty());
    let text = std::fs::read_to_string(owned.join(BundledVddSettings::FILE_NAME)).unwrap();
    assert!(text.contains("<width>2880</width><height>1800</height>"));
    assert!(text.contains("<g_refresh_rate>300</g_refresh_rate>"));
    assert!(BundledVddSettings::owns_text(&text));

    // Legacy single-resolution Veil XML is recognized and upgraded in place.
    let legacy = r#"<?xml version="1.0" encoding="utf-8"?>
<vdd_settings>
  <monitors><count>1</count></monitors>
  <gpu><friendlyname>default</friendlyname></gpu>
  <global><g_refresh_rate>60</g_refresh_rate></global>
  <resolutions><resolution><width>2560</width><height>1440</height><refresh_rate>60</refresh_rate></resolution></resolutions>
  <options><CustomEdid>false</CustomEdid><PreventSpoof>false</PreventSpoof><EdidCeaOverride>false</EdidCeaOverride><HardwareCursor>true</HardwareCursor><SDR10bit>false</SDR10bit><HDRPlus>false</HDRPlus><logging>false</logging><debuglogging>false</debuglogging></options>
</vdd_settings>"#;
    std::fs::write(owned.join(BundledVddSettings::FILE_NAME), legacy).unwrap();
    let upgraded =
        BundledVddSettings::write_resolution(&[&owned.to_string_lossy()], 2560, 1440).unwrap();
    assert!(upgraded.is_empty());
    let upgraded_text = std::fs::read_to_string(owned.join(BundledVddSettings::FILE_NAME)).unwrap();
    assert_eq!(upgraded_text, BundledVddSettings::xml_for(2560, 1440));

    assert!(BundledVddSettings::try_remove_owned_file(
        &owned.to_string_lossy()
    ));

    std::fs::create_dir_all(&foreign_dir).unwrap();
    let foreign = foreign_dir.join(BundledVddSettings::FILE_NAME);
    std::fs::write(&foreign, "<vdd_settings>foreign</vdd_settings>").unwrap();
    assert!(
        BundledVddSettings::write_resolution(&[&foreign_dir.to_string_lossy()], 2560, 1440)
            .is_err()
    );
    assert_eq!(
        std::fs::read_to_string(&foreign).unwrap(),
        "<vdd_settings>foreign</vdd_settings>"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn resolve_vdd_resolution_follows_selected_physical_mode() {
    let (frame, ids) = physical_frame(&[(1, 2560, 1440, 0, 0)]);
    let choice = resolve_vdd_resolution(&frame, &ids);
    assert_eq!(choice.width, 2560);
    assert_eq!(choice.height, 1440);
    assert!(!choice.fell_back);
}

#[test]
fn resolve_vdd_resolution_prefers_origin_then_largest() {
    let (frame, ids) = physical_frame(&[(1, 2560, 1440, 1920, 0), (2, 1920, 1080, 0, 0)]);
    let choice = resolve_vdd_resolution(&frame, &ids);
    assert_eq!((choice.width, choice.height), (1920, 1080));

    let (frame, ids) = physical_frame(&[(1, 1280, 800, 10, 10), (2, 2560, 1440, 20, 20)]);
    let choice = resolve_vdd_resolution(&frame, &ids);
    assert_eq!((choice.width, choice.height), (2560, 1440));
    assert!(!choice.fell_back);
}

#[test]
fn resolve_vdd_resolution_ignores_screens_not_being_closed() {
    let (frame, ids) = physical_frame(&[(1, 1280, 800, 0, 0), (2, 3840, 2160, 1280, 0)]);
    let choice = resolve_vdd_resolution(&frame, &ids[1..]);
    assert_eq!((choice.width, choice.height), (3840, 2160));
}

#[test]
fn resolve_vdd_resolution_falls_back_without_a_usable_mode() {
    let (mut frame, ids) = physical_frame(&[(1, 2560, 1440, 0, 0)]);
    frame.paths[0].source_info.mode_info_idx = 0xFFFF_FFFF;
    let choice = resolve_vdd_resolution(&frame, &ids);
    assert_eq!(choice, VddResolutionChoice::fallback());

    let (frame, ids) = physical_frame(&[(1, 9000, 1000, 0, 0)]);
    let choice = resolve_vdd_resolution(&frame, &ids);
    assert_eq!(choice, VddResolutionChoice::fallback());
}

#[test]
fn driver_reads_hardcoded_lab_directory() {
    assert_eq!(
        BundledVddSettings::DRIVER_READS_DIRECTORY,
        r"C:\VirtualDisplayDriver"
    );
    assert_eq!(BundledVddSettings::FILE_NAME, "vdd_settings.xml");
    let default_xml = BundledVddSettings::default_xml();
    assert!(default_xml.contains("<count>1</count>"));
    assert!(default_xml.contains("<width>1920</width>"));
    assert!(default_xml.contains("<height>1200</height>"));
    assert!(default_xml.contains("<g_refresh_rate>300</g_refresh_rate>"));
}

#[test]
fn write_xml_copies_into_install_and_driver_directories() {
    let root = std::env::temp_dir().join(format!("veil-vdd-settings-{}", std::process::id()));
    let install = root.join("program-vdd");
    let driver = root.join("driver-read");
    let _ = std::fs::remove_dir_all(&root);
    BundledVddSettings::write_xml(&[&install.to_string_lossy(), &driver.to_string_lossy()])
        .unwrap();
    let a = install.join(BundledVddSettings::FILE_NAME);
    let b = driver.join(BundledVddSettings::FILE_NAME);
    assert!(a.exists());
    assert!(b.exists());
    let a_text = std::fs::read_to_string(&a).unwrap().replace("\r\n", "\n");
    assert_eq!(
        BundledVddSettings::default_xml().replace("\r\n", "\n"),
        a_text
    );
    assert_eq!(
        std::fs::read_to_string(&a).unwrap(),
        std::fs::read_to_string(&b).unwrap()
    );
    assert!(BundledVddSettings::try_remove_owned_file(
        &install.to_string_lossy()
    ));
    assert!(!a.exists());
    std::fs::write(&b, "<vdd_settings>foreign</vdd_settings>").unwrap();
    assert!(!BundledVddSettings::try_remove_owned_file(
        &driver.to_string_lossy()
    ));
    assert!(b.exists());
    assert!(BundledVddSettings::write_xml(&[&driver.to_string_lossy()]).is_err());
    let extra = root.join("rollback");
    let created = BundledVddSettings::write_xml(&[&extra.to_string_lossy()]).unwrap();
    assert_eq!(created.len(), 1);
    BundledVddSettings::rollback_created(&created);
    assert!(!extra.join(BundledVddSettings::FILE_NAME).exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn xml_copy_failure_removes_only_new_files() {
    let root = std::env::temp_dir().join(format!("veil-vdd-xml-copy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let first = root.join("first");
    let second = root.join("second");
    std::fs::create_dir(&second).unwrap();
    let foreign = second.join(BundledVddSettings::FILE_NAME);
    std::fs::write(&foreign, "foreign").unwrap();
    assert!(
        BundledVddSettings::write_xml(&[&first.to_string_lossy(), &second.to_string_lossy()])
            .is_err()
    );
    assert!(!first.join(BundledVddSettings::FILE_NAME).exists());
    assert_eq!(std::fs::read_to_string(foreign).unwrap(), "foreign");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn resolve_vdd_resolution_with_dpi_adapts_high_dpi_displays_to_logical_presets() {
    let cases = [
        // 100% scaling or unknown DPI preserves physical resolution.
        (2560, 1440, Some(96), (2560, 1440), None),
        (3840, 2160, None, (3840, 2160), None),
        // Displays at or below 1920x1200 keep native resolution regardless of scaling.
        (1920, 1080, Some(120), (1920, 1080), None),
        (1920, 1200, Some(144), (1920, 1200), None),
        // 16:9 high-DPI displays map to matching 16:9 logical presets.
        (3840, 2160, Some(120), (2560, 1440), Some((3840, 2160, 120))),
        (3840, 2160, Some(144), (2560, 1440), Some((3840, 2160, 144))),
        (3840, 2160, Some(192), (1920, 1080), Some((3840, 2160, 192))),
        (2560, 1440, Some(120), (1920, 1080), Some((2560, 1440, 120))),
        (2560, 1440, Some(144), (1920, 1080), Some((2560, 1440, 144))),
        (5120, 2880, Some(192), (2560, 1440), Some((5120, 2880, 192))),
        // 16:10 high-DPI displays map to matching 16:10 logical presets.
        (3840, 2400, Some(144), (2560, 1600), Some((3840, 2400, 144))),
        (3840, 2400, Some(192), (1920, 1200), Some((3840, 2400, 192))),
        (2560, 1600, Some(120), (1920, 1200), Some((2560, 1600, 120))),
        (2560, 1600, Some(144), (1920, 1200), Some((2560, 1600, 144))),
        (2880, 1800, Some(192), (1920, 1200), Some((2880, 1800, 192))),
        // Ultrawide / 3:2 / odd-sized bounds behave predictably.
        (3440, 1440, Some(144), (1920, 1080), Some((3440, 1440, 144))),
        (3000, 2000, Some(192), (1920, 1200), Some((3000, 2000, 192))),
        (2000, 1050, Some(144), (2000, 1050), None),
    ];

    for (phys_w, phys_h, dpi, expected, expected_adjusted) in cases {
        let (frame, ids) = physical_frame(&[(1, phys_w, phys_h, 0, 0)]);
        let ccd = fakes::FakeCcd::with_paths_rows(
            frame.paths.clone(),
            frame.modes.clone(),
            frame.snapshot.paths.clone(),
        );
        if let Some(dpi_value) = dpi {
            ccd.set_source_dpi(&frame.snapshot.paths[0].source_name, dpi_value);
        }
        let choice = resolve_vdd_resolution_with_dpi(&frame, &ids, |name| ccd.source_dpi(name));
        assert_eq!(
            (
                choice.width,
                choice.height,
                choice.fell_back,
                choice.adjusted_from
            ),
            (expected.0, expected.1, false, expected_adjusted),
            "case {phys_w}x{phys_h} @ {dpi:?}"
        );
    }
}
