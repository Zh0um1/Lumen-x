use crate::error::{PlatformError, PlatformResult};
use crate::traits::{MonitorInfo, WindowManagementService};

pub use crate::traits::WindowRect;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WindowPlacement {
    #[default]
    Centered,
    CursorMonitor,
    Monitor(u32),
    Persisted(WindowRect),
}

#[derive(Clone, Debug, Default)]
pub struct HeadlessWindowManagement {
    pub visible: bool,
    pub non_activating: bool,
    pub placement: Option<WindowPlacement>,
    pub focus_count: usize,
    pub monitors: Vec<MonitorInfo>,
}

impl HeadlessWindowManagement {
    pub fn with_default_monitor() -> Self {
        Self {
            monitors: vec![MonitorInfo {
                id: 1,
                work_area: WindowRect {
                    x: 0,
                    y: 0,
                    width: 1920,
                    height: 1080,
                },
                scale: 2,
            }],
            ..Self::default()
        }
    }
}

impl WindowManagementService for HeadlessWindowManagement {
    fn show_launcher(&mut self, placement: WindowPlacement) -> PlatformResult<()> {
        self.visible = true;
        self.placement = Some(placement);
        Ok(())
    }

    fn hide_launcher(&mut self) -> PlatformResult<()> {
        self.visible = false;
        Ok(())
    }

    fn focus_launcher(&mut self) -> PlatformResult<()> {
        self.focus_count += 1;
        Ok(())
    }

    fn set_non_activating(&mut self, non_activating: bool) -> PlatformResult<()> {
        self.non_activating = non_activating;
        Ok(())
    }

    fn monitors(&mut self) -> PlatformResult<Vec<MonitorInfo>> {
        Ok(self.monitors.clone())
    }

    fn backend_name(&self) -> &'static str {
        "headless"
    }
}

#[derive(Clone, Debug, Default)]
pub struct UnsupportedWindowManagement;

impl WindowManagementService for UnsupportedWindowManagement {
    fn show_launcher(&mut self, _placement: WindowPlacement) -> PlatformResult<()> {
        Err(PlatformError::Unsupported(
            "native launcher window management",
        ))
    }

    fn hide_launcher(&mut self) -> PlatformResult<()> {
        Err(PlatformError::Unsupported(
            "native launcher window management",
        ))
    }

    fn focus_launcher(&mut self) -> PlatformResult<()> {
        Err(PlatformError::Unsupported(
            "native launcher window management",
        ))
    }

    fn set_non_activating(&mut self, _non_activating: bool) -> PlatformResult<()> {
        Err(PlatformError::Unsupported("non-activating launcher panels"))
    }

    fn monitors(&mut self) -> PlatformResult<Vec<MonitorInfo>> {
        Err(PlatformError::Unsupported("monitor enumeration"))
    }

    fn backend_name(&self) -> &'static str {
        "unsupported"
    }
}

/// Centers a launcher-sized rect in a monitor work area, clamping to the edge.
pub fn center_in_work_area(work_area: WindowRect, width: u32, height: u32) -> WindowRect {
    let width = width.min(work_area.width);
    let height = height.min(work_area.height);
    WindowRect {
        x: work_area.x + ((work_area.width - width) / 2) as i32,
        y: work_area.y + ((work_area.height / 3).saturating_sub(height / 2)) as i32,
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headless_window_tracks_visibility_and_non_activation() {
        let mut window = HeadlessWindowManagement::with_default_monitor();
        window.show_launcher(WindowPlacement::Centered).unwrap();
        window.set_non_activating(true).unwrap();
        window.focus_launcher().unwrap();
        assert!(window.visible);
        assert!(window.non_activating);
        assert_eq!(window.focus_count, 1);
        assert_eq!(window.monitors().unwrap().len(), 1);
    }

    #[test]
    fn centering_prefers_the_upper_third_and_respects_work_area() {
        let monitor = WindowRect {
            x: 100,
            y: 50,
            width: 1600,
            height: 900,
        };
        let placed = center_in_work_area(monitor, 720, 480);
        assert_eq!(placed.width, 720);
        assert_eq!(placed.height, 480);
        assert_eq!(placed.x, 100 + 440);
        assert_eq!(placed.y, 50 + 60);
        let clamped = center_in_work_area(monitor, 2_000, 2_000);
        assert_eq!(clamped.width, 1600);
        assert_eq!(clamped.height, 900);
    }
}
