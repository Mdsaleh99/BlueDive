//! The programs BlueDive can open directly, without asking the model.
//!
//! Only programs that ship with Windows are listed, so opening one can never fail because it is
//! not installed. Each entry carries a fixed launch target; nothing the user or the model types
//! is ever passed to the operating system.

/// A program that can be opened directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KnownApp {
    Notepad,
    Calculator,
    Paint,
    FileExplorer,
    Settings,
    SnippingTool,
    ControlPanel,
    Edge,
}

/// Every known program, used to look one up by name.
const ALL_APPS: [KnownApp; 8] = [
    KnownApp::Notepad,
    KnownApp::Calculator,
    KnownApp::Paint,
    KnownApp::FileExplorer,
    KnownApp::Settings,
    KnownApp::SnippingTool,
    KnownApp::ControlPanel,
    KnownApp::Edge,
];

impl KnownApp {
    /// The name shown to the user.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Notepad => "Notepad",
            Self::Calculator => "Calculator",
            Self::Paint => "Paint",
            Self::FileExplorer => "File Explorer",
            Self::Settings => "Settings",
            Self::SnippingTool => "Snipping Tool",
            Self::ControlPanel => "Control Panel",
            Self::Edge => "Microsoft Edge",
        }
    }

    /// What Windows is asked to start: an executable name or a URI scheme.
    pub const fn launch_target(self) -> &'static str {
        match self {
            Self::Notepad => "notepad.exe",
            Self::Calculator => "calc.exe",
            Self::Paint => "mspaint.exe",
            Self::FileExplorer => "explorer.exe",
            Self::Settings => "ms-settings:",
            Self::SnippingTool => "snippingtool.exe",
            Self::ControlPanel => "control.exe",
            Self::Edge => "msedge.exe",
        }
    }

    /// The lowercase names people use for this program.
    const fn names(self) -> &'static [&'static str] {
        match self {
            Self::Notepad => &["notepad"],
            Self::Calculator => &["calculator", "calc"],
            Self::Paint => &["paint", "ms paint", "mspaint"],
            Self::FileExplorer => &["file explorer", "explorer", "windows explorer", "files"],
            Self::Settings => &["settings", "windows settings"],
            Self::SnippingTool => &["snipping tool", "snip and sketch"],
            Self::ControlPanel => &["control panel"],
            Self::Edge => &["edge", "microsoft edge"],
        }
    }

    /// Finds the program a person means by `name` (already lowercase and trimmed).
    pub fn from_name(name: &str) -> Option<Self> {
        ALL_APPS.into_iter().find(|app| app.names().contains(&name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_found_by_their_common_names() {
        assert_eq!(KnownApp::from_name("notepad"), Some(KnownApp::Notepad));
        assert_eq!(KnownApp::from_name("calc"), Some(KnownApp::Calculator));
        assert_eq!(
            KnownApp::from_name("file explorer"),
            Some(KnownApp::FileExplorer)
        );
    }

    #[test]
    fn unknown_names_are_not_guessed() {
        assert_eq!(KnownApp::from_name("photoshop"), None);
        assert_eq!(KnownApp::from_name(""), None);
    }

    #[test]
    fn every_program_has_a_name_a_target_and_a_unique_alias() {
        let mut seen = std::collections::HashSet::new();
        for app in ALL_APPS {
            assert!(!app.display_name().is_empty());
            assert!(!app.launch_target().is_empty());
            for name in app.names() {
                assert!(seen.insert(*name), "alias `{name}` is used twice");
                assert_eq!(KnownApp::from_name(name), Some(app));
            }
        }
    }
}
