use serde::{Deserialize, Serialize};

pub const INTELLI_EXTRACTION_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PerformanceProfile {
    BatterySaver,
    #[default]
    Balanced,
    Performance,
}

impl PerformanceProfile {
    pub const ALL: [Self; 3] = [Self::BatterySaver, Self::Balanced, Self::Performance];

    pub fn label(self) -> &'static str {
        match self {
            Self::BatterySaver => "Battery Saver",
            Self::Balanced => "Balanced",
            Self::Performance => "Performance",
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            Self::BatterySaver => "1 worker, pauses on battery & heavy use, gentle CPU throttling",
            Self::Balanced => "1 OCR worker, 1 semantic worker, incremental background throttling",
            Self::Performance => {
                "Bounded higher throughput while respecting configured memory & queue limits"
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct IntelliSearchConfig {
    /// Whether Intelli Search (OCR + full-text + semantic retrieval) is active in the launcher.
    pub enabled: bool,
    /// Whether background incremental content/OCR/semantic indexing runs automatically.
    pub background_indexing_enabled: bool,
    /// Resource policy preset controlling throttling, worker concurrency, and battery/idle pauses.
    pub performance_profile: PerformanceProfile,
    /// Pause background indexing while running on battery (always honored under Battery Saver).
    pub pause_on_battery: bool,
    /// Throttle or yield when user input / system CPU load is high.
    pub prefer_idle_periods: bool,
    /// Maximum concurrent PP-OCRv5 workers (default 1).
    pub max_ocr_workers: usize,
    /// Maximum concurrent All-MiniLM-L6-v2 semantic workers (default 1).
    pub max_semantic_workers: usize,
    /// Bounded job queue capacity for backpressure.
    pub max_queued_jobs: usize,
    /// Maximum image or document size in MiB processed per job.
    pub max_file_size_mb: u64,
    /// Maximum pixel dimension (width or height) sent to OCR.
    pub max_image_dimension: u32,
    /// Maximum pages processed per PDF document.
    pub max_pdf_pages: usize,
    /// Seconds of indexing inactivity before unloading heavy models from RAM.
    pub model_idle_unload_secs: u64,
    /// Target token length per paragraph-aware chunk (<= 120 tokens fits MiniLM's 128-token window).
    pub chunk_target_tokens: usize,
    /// Token overlap carried across consecutive chunks.
    pub chunk_overlap_tokens: usize,
    /// Extensions excluded from content extraction and OCR.
    pub excluded_extensions: Vec<String>,
    /// Preferred OCR language tag (e.g. "en").
    pub ocr_language: String,
}

impl Default for IntelliSearchConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            background_indexing_enabled: true,
            performance_profile: PerformanceProfile::Balanced,
            pause_on_battery: true,
            prefer_idle_periods: true,
            max_ocr_workers: 1,
            max_semantic_workers: 1,
            max_queued_jobs: 512,
            max_file_size_mb: 10,
            max_image_dimension: 2560,
            max_pdf_pages: 30,
            model_idle_unload_secs: 45,
            chunk_target_tokens: 110,
            chunk_overlap_tokens: 20,
            excluded_extensions: vec![
                "exe", "dll", "so", "dylib", "bin", "iso", "zip", "7z", "tar", "gz", "obj", "o",
                "a", "pdb", "pyc",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            ocr_language: "en".to_string(),
        }
    }
}

impl IntelliSearchConfig {
    /// Apply preset limits corresponding to a chosen resource profile.
    pub fn apply_profile(&mut self, profile: PerformanceProfile) {
        self.performance_profile = profile;
        match profile {
            PerformanceProfile::BatterySaver => {
                self.pause_on_battery = true;
                self.prefer_idle_periods = true;
                self.max_ocr_workers = 1;
                self.max_semantic_workers = 1;
                self.max_image_dimension = 1920;
                self.model_idle_unload_secs = 20;
            }
            PerformanceProfile::Balanced => {
                self.pause_on_battery = true;
                self.prefer_idle_periods = true;
                self.max_ocr_workers = 1;
                self.max_semantic_workers = 1;
                self.max_image_dimension = 2560;
                self.model_idle_unload_secs = 45;
            }
            PerformanceProfile::Performance => {
                self.pause_on_battery = false;
                self.prefer_idle_periods = false;
                self.max_ocr_workers = 2;
                self.max_semantic_workers = 1;
                self.max_image_dimension = 3200;
                self.model_idle_unload_secs = 120;
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntelliIndexingStage {
    #[default]
    Idle,
    Discovering,
    Extracting,
    ProcessingOcr,
    GeneratingEmbeddings,
    UpdatingIndex,
    Paused,
    Completed,
    Failed,
}

impl IntelliIndexingStage {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Discovering => "Discovering files",
            Self::Extracting => "Extracting document text",
            Self::ProcessingOcr => "Processing OCR",
            Self::GeneratingEmbeddings => "Generating embeddings",
            Self::UpdatingIndex => "Updating search index",
            Self::Paused => "Paused",
            Self::Completed => "Completed",
            Self::Failed => "Failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntelliFailureRecord {
    pub path: String,
    pub reason: String,
    pub epoch_secs: i64,
}

#[derive(Debug, Clone, Default)]
pub struct IntelliStatsSnapshot {
    pub stage: IntelliIndexingStage,
    pub is_paused: bool,
    pub total_discovered_files: usize,
    pub total_indexed_documents: usize,
    pub images_processed: usize,
    pub pdfs_processed: usize,
    pub text_files_processed: usize,
    pub ocr_jobs_completed: usize,
    pub semantic_chunks_created: usize,
    pub queued_jobs: usize,
    pub storage_bytes: u64,
    pub last_indexed_epoch: Option<i64>,
    pub failures: Vec<IntelliFailureRecord>,
    pub ocr_model_loaded: bool,
    pub semantic_model_loaded: bool,
    pub on_battery: bool,
    pub status_detail: String,
}
