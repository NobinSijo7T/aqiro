use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResultCategory {
    Application,
    File,
    Folder,
    Document,
    Image,
    Clipboard,
    Settings,
    Web,
    Command,
    Developer,
    Plugin,
}

impl ResultCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::Application => "Apps",
            Self::File => "Files",
            Self::Folder => "Folders",
            Self::Document => "Docs",
            Self::Image => "Images",
            Self::Clipboard => "Clipboard",
            Self::Settings => "Settings",
            Self::Web => "Web",
            Self::Command => "Commands",
            Self::Developer => "Dev",
            Self::Plugin => "Plugins",
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::Application => "APP",
            Self::File => "FILE",
            Self::Folder => "DIR",
            Self::Document => "DOC",
            Self::Image => "IMG",
            Self::Clipboard => "CLIP",
            Self::Settings => "SYS",
            Self::Web => "WEB",
            Self::Command => "CMD",
            Self::Developer => "DEV",
            Self::Plugin => "EXT",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IconHint {
    App { path: Option<PathBuf> },
    File { extension: Option<String> },
    Folder,
    Search,
    Settings,
    Terminal,
    Globe,
    Clipboard,
    Custom(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    LaunchApp {
        executable: PathBuf,
        args: Vec<String>,
        working_dir: Option<PathBuf>,
        run_as_admin: bool,
    },
    OpenPath {
        path: PathBuf,
    },
    OpenWith {
        path: PathBuf,
    },
    RevealInFileManager {
        path: PathBuf,
    },
    CopyText {
        text: String,
    },
    DeletePath {
        path: PathBuf,
    },
    OpenUrl {
        url: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultAction {
    pub id: String,
    pub label: String,
    pub shortcut_hint: Option<String>,
    pub requires_confirmation: bool,
    pub is_destructive: bool,
    pub kind: ActionKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchSpan {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilePreviewInfo {
    pub path: PathBuf,
    pub size_bytes: u64,
    pub modified_epoch_secs: i64,
    pub extension: Option<String>,
    pub is_dir: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntelliMatchInfo {
    pub badges: Vec<String>,
    pub snippet: String,
    pub page_number: Option<u32>,
    pub line_number: Option<u32>,
    pub extracted_preview: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    pub provider_id: String,
    pub result_id: String,
    pub title: String,
    pub description: String,
    pub icon: IconHint,
    pub category: ResultCategory,
    pub relevance_score: f64,
    pub usage_score: f64,
    pub uri_or_payload: String,
    pub title_match_indices: Vec<usize>,
    pub actions: Vec<ResultAction>,
    pub preview: Option<FilePreviewInfo>,
    #[serde(default)]
    pub intelli_info: Option<IntelliMatchInfo>,
}

impl SearchResult {
    pub fn combined_score(&self) -> f64 {
        self.relevance_score + self.usage_score
    }

    pub fn primary_action(&self) -> Option<&ResultAction> {
        self.actions.first()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderDescriptor {
    pub id: String,
    pub name: String,
    pub description: String,
    pub prefix: Option<String>,
    pub default_priority: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexedEntry {
    pub path: PathBuf,
    pub name: String,
    pub name_lower: String,
    pub parent_display: String,
    pub extension: Option<String>,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub modified_epoch_secs: i64,
}
