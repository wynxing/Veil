use crate::capability::ScreenIdentity;
use crate::native::CcdFrame;
use crate::topology::PathOps;
use serde::{Deserialize, Serialize};

pub const VDD_MODE_PRESETS: &[(u32, u32)] = &[
    (1280, 720),
    (1920, 1080),
    (1920, 1200),
    (2560, 1440),
    (2560, 1600),
    (3840, 2160),
];

pub const VDD_REFRESH_RATES: &[u32] = &[60, 120, 144, 165, 240, 300];

pub struct BundledVddSettings;

impl BundledVddSettings {
    pub const DRIVER_READS_DIRECTORY: &'static str = r"C:\VirtualDisplayDriver";
    pub const FILE_NAME: &'static str = "vdd_settings.xml";
    pub const FALLBACK_WIDTH: u32 = 1920;
    pub const FALLBACK_HEIGHT: u32 = 1200;
    pub const MIN_WIDTH: u32 = 800;
    pub const MAX_WIDTH: u32 = 7680;
    pub const MIN_HEIGHT: u32 = 600;
    pub const MAX_HEIGHT: u32 = 4320;
    const LEGACY_XML: &'static str = r#"<?xml version="1.0" encoding="utf-8"?>
<vdd_settings>
  <monitors><count>1</count></monitors>
  <gpu><friendlyname>default</friendlyname></gpu>
  <global><g_refresh_rate>60</g_refresh_rate></global>
  <resolutions><resolution><width>1920</width><height>1200</height><refresh_rate>60</refresh_rate></resolution></resolutions>
  <options><CustomEdid>false</CustomEdid><PreventSpoof>false</PreventSpoof><EdidCeaOverride>false</EdidCeaOverride><HardwareCursor>true</HardwareCursor><SDR10bit>false</SDR10bit><HDRPlus>false</HDRPlus><logging>false</logging><debuglogging>false</debuglogging></options>
</vdd_settings>"#;

    pub fn resolutions_for(width: u32, height: u32) -> Vec<(u32, u32)> {
        let primary = if Self::accepted(width, height) {
            (width, height)
        } else {
            (Self::FALLBACK_WIDTH, Self::FALLBACK_HEIGHT)
        };
        let mut modes = Vec::with_capacity(VDD_MODE_PRESETS.len() + 1);
        modes.push(primary);
        for &preset in VDD_MODE_PRESETS {
            if preset != primary {
                modes.push(preset);
            }
        }
        modes
    }

    pub fn default_xml() -> String {
        Self::xml_for(Self::FALLBACK_WIDTH, Self::FALLBACK_HEIGHT)
    }

    pub fn xml_for(width: u32, height: u32) -> String {
        let mut global_rates = String::new();
        for rate in VDD_REFRESH_RATES {
            global_rates.push_str(&format!("<g_refresh_rate>{rate}</g_refresh_rate>"));
        }
        let mut resolutions = String::new();
        for (res_width, res_height) in Self::resolutions_for(width, height) {
            resolutions.push_str(&format!(
                "<resolution><width>{res_width}</width><height>{res_height}</height><refresh_rate>60</refresh_rate></resolution>"
            ));
        }
        format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<vdd_settings>\n\
  <monitors><count>1</count></monitors>\n\
  <gpu><friendlyname>default</friendlyname></gpu>\n\
  <global>{global_rates}</global>\n\
  <resolutions>{resolutions}</resolutions>\n\
  <options><CustomEdid>false</CustomEdid><PreventSpoof>false</PreventSpoof><EdidCeaOverride>false</EdidCeaOverride><HardwareCursor>true</HardwareCursor><SDR10bit>false</SDR10bit><HDRPlus>false</HDRPlus><logging>false</logging><debuglogging>false</debuglogging></options>\n\
</vdd_settings>"
        )
    }

    fn legacy_xml_for(width: u32, height: u32) -> String {
        Self::LEGACY_XML
            .replace("<width>1920</width>", &format!("<width>{width}</width>"))
            .replace(
                "<height>1200</height>",
                &format!("<height>{height}</height>"),
            )
    }

    pub fn accepted(width: u32, height: u32) -> bool {
        (Self::MIN_WIDTH..=Self::MAX_WIDTH).contains(&width)
            && (Self::MIN_HEIGHT..=Self::MAX_HEIGHT).contains(&height)
    }

    pub fn write_xml(directories: &[&str]) -> Result<Vec<String>, String> {
        Self::write_resolution(directories, Self::FALLBACK_WIDTH, Self::FALLBACK_HEIGHT)
    }

    pub fn write_resolution(
        directories: &[&str],
        width: u32,
        height: u32,
    ) -> Result<Vec<String>, String> {
        let xml = Self::xml_for(width, height);
        let mut created = Vec::new();
        let mut seen = Vec::new();
        let mut originals = Vec::new();
        let result = (|| -> Result<(), String> {
            for dir in directories {
                if dir.trim().is_empty() {
                    continue;
                }
                if seen.iter().any(|s: &String| s.eq_ignore_ascii_case(dir)) {
                    continue;
                }
                seen.push((*dir).to_string());
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                let path = std::path::Path::new(dir).join(Self::FILE_NAME);
                if path.exists() {
                    if !Self::owns_file(&path) {
                        return Err(format!(
                            "已有他人的 {}：{}",
                            Self::FILE_NAME,
                            path.display()
                        ));
                    }
                    originals.push((
                        path.clone(),
                        std::fs::read(&path).map_err(|e| e.to_string())?,
                    ));
                    std::fs::write(&path, &xml).map_err(|e| e.to_string())?;
                    continue;
                }
                std::fs::write(&path, &xml).map_err(|e| e.to_string())?;
                created.push(path.to_string_lossy().into_owned());
            }
            Ok(())
        })();
        if let Err(e) = result {
            Self::rollback_created(&created);
            for (path, content) in originals.into_iter().rev() {
                std::fs::write(path, content)
                    .map_err(|err| format!("{e}；恢复旧配置失败：{err}"))?;
            }
            return Err(e);
        }
        Ok(created)
    }

    pub fn write_requested(directories: &[&str]) -> Result<Vec<String>, String> {
        let (width, height) = VddResolutionRequest::read_active()
            .map(|request| (request.width, request.height))
            .filter(|(width, height)| Self::accepted(*width, *height))
            .unwrap_or((Self::FALLBACK_WIDTH, Self::FALLBACK_HEIGHT));
        Self::write_resolution(directories, width, height)
    }

    pub fn owns_text(text: &str) -> bool {
        let normalized = Self::normalize(text);
        if let Some((width, height)) = first_resolution(&normalized) {
            if Self::accepted(width, height)
                && normalized == Self::normalize(&Self::xml_for(width, height))
            {
                return true;
            }
        }
        if let Some((width, height)) = single_resolution(&normalized) {
            if normalized == Self::normalize(&Self::legacy_xml_for(width, height)) {
                return true;
            }
        }
        false
    }

    pub fn owns_file(path: &std::path::Path) -> bool {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::owns_text(&text),
            Err(_) => false,
        }
    }

    pub fn try_remove_owned_file(directory: &str) -> bool {
        if directory.trim().is_empty() {
            return false;
        }
        let path = std::path::Path::new(directory).join(Self::FILE_NAME);
        if !Self::owns_file(&path) {
            return false;
        }
        std::fs::remove_file(path).is_ok()
    }

    pub fn rollback_created(paths: &[String]) {
        for path in paths {
            if path.trim().is_empty() {
                continue;
            }
            if let Some(dir) = std::path::Path::new(path).parent() {
                Self::try_remove_owned_file(&dir.to_string_lossy());
            }
        }
    }

    fn normalize(text: &str) -> String {
        text.replace("\r\n", "\n")
    }
}

fn first_tag(text: &str, tag: &str) -> Option<u32> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = text.find(&open)?;
    let after = start + open.len();
    let end = text[after..].find(&close)? + after;
    text[after..end].trim().parse().ok()
}

fn first_resolution(text: &str) -> Option<(u32, u32)> {
    let start = text.find("<resolution>")?;
    let after = start + "<resolution>".len();
    let end = text[after..].find("</resolution>")? + after;
    let block = &text[after..end];
    Some((first_tag(block, "width")?, first_tag(block, "height")?))
}

fn single_tag(text: &str, tag: &str) -> Option<u32> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = text.find(&open)?;
    let after = start + open.len();
    if text[..start].contains(&open) || text[after..].contains(&open) {
        return None;
    }
    let end = text[after..].find(&close)? + after;
    text[after..end].trim().parse().ok()
}

fn single_resolution(text: &str) -> Option<(u32, u32)> {
    Some((single_tag(text, "width")?, single_tag(text, "height")?))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VddResolutionRequest {
    pub width: u32,
    pub height: u32,
}

impl VddResolutionRequest {
    pub fn active_path() -> std::path::PathBuf {
        vdd_mode_directory().join("vdd-mode-active.json")
    }

    pub fn write_active(&self) -> Result<(), String> {
        crate::session::JsonUtil::write_atomic(Self::active_path(), self)
    }

    pub fn read_active() -> Option<Self> {
        crate::session::JsonUtil::try_read(Self::active_path())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VddResolutionChoice {
    pub width: u32,
    pub height: u32,
    pub fell_back: bool,
    pub adjusted_from: Option<(u32, u32, u32)>,
}

impl VddResolutionChoice {
    pub fn fallback() -> Self {
        Self {
            width: BundledVddSettings::FALLBACK_WIDTH,
            height: BundledVddSettings::FALLBACK_HEIGHT,
            fell_back: true,
            adjusted_from: None,
        }
    }
}

pub fn resolve_vdd_resolution(
    frame: &CcdFrame,
    selected: &[ScreenIdentity],
) -> VddResolutionChoice {
    resolve_vdd_resolution_with_dpi(frame, selected, |_| None)
}

pub fn resolve_vdd_resolution_with_dpi<F>(
    frame: &CcdFrame,
    selected: &[ScreenIdentity],
    mut dpi_for_source: F,
) -> VddResolutionChoice
where
    F: FnMut(&str) -> Option<u32>,
{
    let mut matches: Vec<(crate::native::DisplayConfigSourceMode, String)> = Vec::new();
    for (path, row) in frame.paths.iter().zip(frame.snapshot.paths.iter()) {
        if !row.active || !row.is_physical() {
            continue;
        }
        if !selected.iter().any(|id| id.matches(&row.identity())) {
            continue;
        }
        let Some(index) = PathOps::source_mode_index(path, &frame.modes) else {
            continue;
        };
        let mode = frame.modes[index].source_mode();
        if BundledVddSettings::accepted(mode.width, mode.height) {
            matches.push((mode, row.source_name.clone()));
        }
    }
    if matches.is_empty() {
        return VddResolutionChoice::fallback();
    }
    matches.sort_by(|(left, _), (right, _)| {
        let left_origin = left.position.x == 0 && left.position.y == 0;
        let right_origin = right.position.x == 0 && right.position.y == 0;
        right_origin
            .cmp(&left_origin)
            .then_with(|| {
                (right.width as u64 * right.height as u64)
                    .cmp(&(left.width as u64 * left.height as u64))
            })
            .then_with(|| right.width.cmp(&left.width))
    });
    let (best_mode, best_source) = &matches[0];
    let dpi = (!best_source.is_empty())
        .then(|| dpi_for_source(best_source))
        .flatten()
        .filter(|&value| value > 96);
    let (width, height, adjusted_from) =
        adapt_logical_resolution(best_mode.width, best_mode.height, dpi);
    VddResolutionChoice {
        width,
        height,
        fell_back: false,
        adjusted_from,
    }
}

fn adapt_logical_resolution(
    width: u32,
    height: u32,
    dpi: Option<u32>,
) -> (u32, u32, Option<(u32, u32, u32)>) {
    let Some(dpi) = dpi.filter(|&value| value > 96) else {
        return (width, height, None);
    };
    if width <= 1920 && height <= 1200 {
        return (width, height, None);
    }
    let logical_w = (width as f64) * 96.0 / (dpi as f64);
    let logical_h = (height as f64) * 96.0 / (dpi as f64);
    let phys_aspect = (width as f64) / (height as f64);
    let candidates: Vec<(u32, u32)> = VDD_MODE_PRESETS
        .iter()
        .copied()
        .filter(|&(pw, ph)| pw >= 1920 && ph >= 1080 && pw <= width && ph <= height)
        .collect();
    if candidates.is_empty() {
        return (width, height, None);
    }
    let min_aspect_diff = candidates
        .iter()
        .map(|&(pw, ph)| ((pw as f64) / (ph as f64) - phys_aspect).abs())
        .fold(f64::INFINITY, f64::min);
    let best = candidates
        .into_iter()
        .filter(|&(pw, ph)| {
            ((pw as f64) / (ph as f64) - phys_aspect).abs() <= min_aspect_diff + 0.05
        })
        .min_by(|&(lw, lh), &(rw, rh)| {
            let l_err = ((lw as f64 - logical_w) / logical_w).powi(2)
                + ((lh as f64 - logical_h) / logical_h).powi(2);
            let r_err = ((rw as f64 - logical_w) / logical_w).powi(2)
                + ((rh as f64 - logical_h) / logical_h).powi(2);
            l_err
                .total_cmp(&r_err)
                .then_with(|| (lw as u64 * lh as u64).cmp(&(rw as u64 * rh as u64)))
        });
    match best {
        Some((pw, ph)) if (pw, ph) != (width, height) => (pw, ph, Some((width, height, dpi))),
        _ => (width, height, None),
    }
}

fn vdd_mode_directory() -> std::path::PathBuf {
    #[cfg(test)]
    {
        std::env::temp_dir().join("veil-vdd-mode")
    }
    #[cfg(not(test))]
    {
        crate::session::SessionPaths::root()
    }
}
