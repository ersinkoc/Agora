//! The page zoom: the native View menu's items, and the hub page's `page_zoom` command (ADR-0048 Amendment C), which takes the same
//! steps on the same level.

const IN: &str = "page-zoom-in";
const OUT: &str = "page-zoom-out";
const RESET: &str = "page-zoom-reset";

pub const ITEMS: [(&str, &str); 3] = [
    (IN, "desktop-menu-zoom-in"),
    (OUT, "desktop-menu-zoom-out"),
    (RESET, "desktop-menu-actual-size"),
];

/// The menu item a `page_zoom` step stands for: `in`, `out` or `reset`; nothing else.
pub fn for_step(step: &str) -> Option<&'static str> {
    match step {
        "in" => Some(IN),
        "out" => Some(OUT),
        "reset" => Some(RESET),
        _ => None,
    }
}

/// Command does not belong to terminal programs. Control does, so other systems get menu items without native accelerators.
pub fn accelerator(id: &str, command: bool) -> Option<&'static str> {
    if !command {
        return None;
    }
    match id {
        IN => Some("Cmd+Equal"),
        OUT => Some("Cmd+Minus"),
        RESET => Some("Cmd+Digit0"),
        _ => None,
    }
}

/// An integer percentage avoids drift when the person zooms in and out repeatedly. Each window starts at its actual size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level(u16);

impl Default for Level {
    fn default() -> Self {
        Self(100)
    }
}

impl Level {
    pub fn for_menu(self, id: &str) -> Option<Self> {
        match id {
            IN => Some(Self(self.0.saturating_add(10).min(300))),
            OUT => Some(Self(self.0.saturating_sub(10).max(50))),
            RESET => Some(Self::default()),
            _ => None,
        }
    }

    pub fn factor(self) -> f64 {
        f64::from(self.0) / 100.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_control_keys_are_never_native_menu_accelerators() {
        for (id, _) in ITEMS {
            assert_eq!(accelerator(id, false), None);
            assert!(accelerator(id, true).unwrap().starts_with("Cmd+"));
        }
    }

    #[test]
    fn the_page_names_a_step_never_a_level() {
        assert_eq!(for_step("in"), Some(IN));
        assert_eq!(for_step("out"), Some(OUT));
        assert_eq!(for_step("reset"), Some(RESET));
        for other in ["", "IN", "200", "page-zoom-in", "in "] {
            assert_eq!(for_step(other), None, "{other:?}");
        }
    }

    #[test]
    fn zoom_in_and_out_return_to_the_same_size_without_drift() {
        let mut level = Level::default();
        for _ in 0..10 {
            level = level.for_menu(IN).unwrap();
        }
        assert_eq!(level.factor(), 2.0);
        for _ in 0..10 {
            level = level.for_menu(OUT).unwrap();
        }
        assert_eq!(level, Level::default());
        assert_eq!(level.for_menu("open-safe-mode"), None);
    }

    #[test]
    fn zoom_is_bounded_and_actual_size_resets_from_either_bound() {
        let mut level = Level::default();
        for id in [IN, OUT] {
            for _ in 0..100 {
                level = level.for_menu(id).unwrap();
            }
            assert_eq!(level.factor(), if id == IN { 3.0 } else { 0.5 });
            level = level.for_menu(RESET).unwrap();
            assert_eq!(level, Level::default());
        }
    }
}
