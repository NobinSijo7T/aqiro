use crate::extractor::ContentSourceKind;
use aqiro_core::storage::now_epoch_secs;
use aqiro_core::{IntelliFailureRecord, IntelliSearchConfig};
use aqiro_semantic::{SEMANTIC_MODEL_VERSION, decode_f16_le_dot, encode_f16_le};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tantivy::collector::TopDocs;
use tantivy::query::{
    BooleanQuery, Occur, PhraseQuery, Query, QueryParser as TantivyQP, TermQuery,
};
use tantivy::schema::{IndexRecordOption, STORED, STRING, Schema, TEXT, TantivyDocument, Value};
use tantivy::{Index, IndexReader, IndexWriter, ReloadPolicy, Term};

#[derive(Debug, Clone)]
pub struct ChunkToPersist {
    pub chunk_index: usize,
    pub source_kind: ContentSourceKind,
    pub page_number: Option<u32>,
    pub line_start: Option<u32>,
    pub content_text: String,
    pub embedding: Vec<f32>,
}

#[derive(Debug, Clone)]
pub struct IntelliChunkHit {
    pub path: PathBuf,
    pub file_name: String,
    pub file_kind: String,
    pub source_kind: ContentSourceKind,
    pub page_number: Option<u32>,
    pub line_start: Option<u32>,
    pub content_text: String,
    pub score: f32,
}

#[derive(Debug, Clone)]
pub struct QueuedJob {
    pub path: PathBuf,
    pub size_bytes: u64,
    pub modified_epoch: i64,
}

#[derive(Debug, Clone, Default)]
pub struct IntelliProgressDetails {
    pub pending_files: Vec<PathBuf>,
    pub pending_total: usize,
    pub pending_offset: usize,
    pub pending_page_size: usize,
    pub recently_completed_files: Vec<PathBuf>,
}

impl IntelliProgressDetails {
    pub fn sort_by_extension(&mut self) {
        fn key(path: &Path) -> (String, String) {
            (
                path.extension()
                    .map(|extension| extension.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default(),
                path.to_string_lossy().to_ascii_lowercase(),
            )
        }
        self.pending_files.sort_by_cached_key(|path| key(path));
        self.recently_completed_files
            .sort_by_cached_key(|path| key(path));
    }
}

#[derive(Debug, Clone, Default)]
pub struct DbAggregateStats {
    pub total_indexed_documents: usize,
    pub images_processed: usize,
    pub pdfs_processed: usize,
    pub text_files_processed: usize,
    pub ocr_jobs_completed: usize,
    pub semantic_chunks_created: usize,
    pub queued_jobs: usize,
    pub last_indexed_epoch: Option<i64>,
    pub failures: Vec<IntelliFailureRecord>,
}

#[derive(Clone)]
pub struct IntelliStore {
    conn: Arc<Mutex<Connection>>,
    tantivy: Arc<ContentTantivy>,
    db_path: Option<PathBuf>,
    tantivy_dir: Option<PathBuf>,
    cached_storage_bytes: Arc<AtomicU64>,
}

struct ContentTantivy {
    reader: IndexReader,
    writer: Option<Mutex<IndexWriter>>,
    f_path: tantivy::schema::Field,
    f_file_name: tantivy::schema::Field,
    f_file_kind: tantivy::schema::Field,
    f_source_kind: tantivy::schema::Field,
    f_page_number: tantivy::schema::Field,
    f_line_start: tantivy::schema::Field,
    f_content: tantivy::schema::Field,
}

impl ContentTantivy {
    fn open_or_ram(dir: Option<&Path>, read_only: bool) -> tantivy::Result<Self> {
        let mut sb = Schema::builder();
        let f_path = sb.add_text_field("path", STRING | STORED);
        let f_file_name = sb.add_text_field("file_name", TEXT | STORED);
        let f_file_kind = sb.add_text_field("file_kind", STRING | STORED);
        let f_source_kind = sb.add_text_field("source_kind", STRING | STORED);
        let f_page_number = sb.add_u64_field("page_number", STORED);
        let f_line_start = sb.add_u64_field("line_start", STORED);
        let f_content = sb.add_text_field("content_text", TEXT | STORED);
        let schema = sb.build();

        let mut last_err = None;
        let mut opened = None;
        for attempt in 0..5 {
            let res: tantivy::Result<(Index, Option<IndexWriter>)> = if read_only {
                let d = dir.ok_or_else(|| {
                    tantivy::TantivyError::InvalidArgument(
                        "read-only Intelli index path is missing".into(),
                    )
                })?;
                Index::open(tantivy::directory::MmapDirectory::open(d)?).map(|idx| (idx, None))
            } else if let Some(d) = dir {
                std::fs::create_dir_all(d).map_err(|e| {
                    tantivy::TantivyError::SystemError(format!(
                        "failed to create Intelli Tantivy directory: {e}"
                    ))
                })?;
                let idx = Index::open_or_create(
                    tantivy::directory::MmapDirectory::open(d)?,
                    schema.clone(),
                )?;
                let writer = idx.writer_with_num_threads(1, 15_000_000)?;
                Ok((idx, Some(writer)))
            } else {
                let idx = Index::create_in_ram(schema.clone());
                let writer = idx.writer_with_num_threads(1, 15_000_000)?;
                Ok((idx, Some(writer)))
            };
            match res {
                Ok(pair) => {
                    opened = Some(pair);
                    break;
                }
                Err(err) => {
                    let retryable = matches!(
                        err,
                        tantivy::TantivyError::LockFailure(_, _)
                            | tantivy::TantivyError::IoError(_)
                    );
                    last_err = Some(err);
                    if !retryable || attempt == 4 {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(120));
                }
            }
        }
        let (index, writer) = opened.ok_or_else(|| {
            last_err.unwrap_or_else(|| {
                tantivy::TantivyError::SystemError("failed to open Intelli Tantivy index".into())
            })
        })?;
        let writer = writer.map(Mutex::new);
        let reader = index
            .reader_builder()
            .reload_policy(ReloadPolicy::Manual)
            .try_into()?;

        Ok(Self {
            reader,
            writer,
            f_path,
            f_file_name,
            f_file_kind,
            f_source_kind,
            f_page_number,
            f_line_start,
            f_content,
        })
    }

    fn replace_document_chunks(
        &self,
        path: &str,
        file_name: &str,
        file_kind: &str,
        chunks: &[ChunkToPersist],
    ) -> tantivy::Result<()> {
        let mut writer = self
            .writer
            .as_ref()
            .ok_or_else(|| {
                tantivy::TantivyError::InvalidArgument("read-only Intelli index".into())
            })?
            .lock()
            .expect("intelli tantivy writer lock");
        writer.delete_term(Term::from_field_text(self.f_path, path));
        for ch in chunks {
            let mut doc = TantivyDocument::default();
            doc.add_text(self.f_path, path);
            doc.add_text(self.f_file_name, file_name);
            doc.add_text(self.f_file_kind, file_kind);
            doc.add_text(self.f_source_kind, ch.source_kind.as_str());
            doc.add_u64(self.f_page_number, u64::from(ch.page_number.unwrap_or(0)));
            doc.add_u64(self.f_line_start, u64::from(ch.line_start.unwrap_or(0)));
            doc.add_text(self.f_content, &ch.content_text);
            writer.add_document(doc)?;
        }
        writer.commit()?;
        self.reader.reload()?;
        Ok(())
    }

    fn delete_paths(&self, paths: &[String]) -> tantivy::Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        let mut writer = self
            .writer
            .as_ref()
            .ok_or_else(|| {
                tantivy::TantivyError::InvalidArgument("read-only Intelli index".into())
            })?
            .lock()
            .expect("intelli tantivy writer lock");
        for p in paths {
            writer.delete_term(Term::from_field_text(self.f_path, p));
        }
        writer.commit()?;
        self.reader.reload()?;
        Ok(())
    }

    fn clear_all(&self) -> tantivy::Result<()> {
        let mut writer = self
            .writer
            .as_ref()
            .ok_or_else(|| {
                tantivy::TantivyError::InvalidArgument("read-only Intelli index".into())
            })?
            .lock()
            .expect("intelli tantivy writer lock");
        writer.delete_all_documents()?;
        writer.commit()?;
        self.reader.reload()?;
        Ok(())
    }

    fn search(&self, raw_query: &str, limit: usize) -> Vec<IntelliChunkHit> {
        let trimmed = raw_query.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        let _ = self.reader.reload();
        let searcher = self.reader.searcher();
        let mut qp = TantivyQP::for_index(searcher.index(), vec![self.f_content, self.f_file_name]);
        qp.set_conjunction_by_default();

        let words: Vec<&str> = trimmed
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.len() >= 2)
            .collect();
        if words.is_empty() {
            return Vec::new();
        }

        let mut clauses: Vec<(Occur, Box<dyn Query>)> = Vec::new();
        if let Ok(parsed) = qp.parse_query(&words.join(" ")) {
            clauses.push((Occur::Should, parsed));
        }
        // Or-fallback so natural language queries still hit partial keyword content
        let mut should_terms: Vec<(Occur, Box<dyn Query>)> = Vec::new();
        for w in &words {
            let lw = w.to_ascii_lowercase();
            should_terms.push((
                Occur::Should,
                Box::new(TermQuery::new(
                    Term::from_field_text(self.f_content, &lw),
                    IndexRecordOption::WithFreqsAndPositions,
                )),
            ));
        }
        if !should_terms.is_empty() {
            clauses.push((Occur::Should, Box::new(BooleanQuery::new(should_terms))));
        }
        if words.len() >= 2 {
            let phrase_terms: Vec<Term> = words
                .iter()
                .map(|w| Term::from_field_text(self.f_content, &w.to_ascii_lowercase()))
                .collect();
            clauses.push((Occur::Should, Box::new(PhraseQuery::new(phrase_terms))));
        }

        let combined = BooleanQuery::new(clauses);
        let Ok(top) = searcher.search(
            &combined,
            &TopDocs::with_limit(limit.max(1)).order_by_score(),
        ) else {
            return Vec::new();
        };

        let mut hits = Vec::with_capacity(top.len());
        for (score, addr) in top {
            if let Ok(doc) = searcher.doc::<TantivyDocument>(addr)
                && let (Some(p), Some(fnm), Some(fk), Some(sk), Some(txt)) = (
                    doc.get_first(self.f_path).and_then(|v| v.as_str()),
                    doc.get_first(self.f_file_name).and_then(|v| v.as_str()),
                    doc.get_first(self.f_file_kind).and_then(|v| v.as_str()),
                    doc.get_first(self.f_source_kind).and_then(|v| v.as_str()),
                    doc.get_first(self.f_content).and_then(|v| v.as_str()),
                )
            {
                let page_raw = doc
                    .get_first(self.f_page_number)
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let line_raw = doc
                    .get_first(self.f_line_start)
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                hits.push(IntelliChunkHit {
                    path: PathBuf::from(p),
                    file_name: fnm.to_string(),
                    file_kind: fk.to_string(),
                    source_kind: ContentSourceKind::from_db(sk),
                    page_number: (page_raw > 0).then_some(page_raw as u32),
                    line_start: (line_raw > 0).then_some(line_raw as u32),
                    content_text: txt.to_string(),
                    score,
                });
            }
        }
        hits
    }
}

impl IntelliStore {
    pub fn open(db_path: &Path, tantivy_dir: &Path) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let conn = Connection::open(db_path).map_err(|e| e.to_string())?;
        let _ = conn.busy_timeout(std::time::Duration::from_secs(5));
        let tantivy =
            ContentTantivy::open_or_ram(Some(tantivy_dir), false).map_err(|e| e.to_string())?;
        let store = Self {
            conn: Arc::new(Mutex::new(conn)),
            tantivy: Arc::new(tantivy),
            db_path: Some(db_path.to_path_buf()),
            tantivy_dir: Some(tantivy_dir.to_path_buf()),
            cached_storage_bytes: Arc::new(AtomicU64::new(0)),
        };
        store.init_schema()?;
        store.refresh_storage_bytes();
        Ok(store)
    }

    /// Opens the shared IntelliSearch indexes without acquiring write access.
    pub fn open_read_only(db_path: &Path, tantivy_dir: &Path) -> Result<Self, String> {
        let conn = Connection::open_with_flags(
            db_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| e.to_string())?;
        let _ = conn.busy_timeout(std::time::Duration::from_secs(5));
        let tantivy =
            ContentTantivy::open_or_ram(Some(tantivy_dir), true).map_err(|e| e.to_string())?;
        let store = Self {
            conn: Arc::new(Mutex::new(conn)),
            tantivy: Arc::new(tantivy),
            db_path: Some(db_path.to_path_buf()),
            tantivy_dir: Some(tantivy_dir.to_path_buf()),
            cached_storage_bytes: Arc::new(AtomicU64::new(0)),
        };
        store.refresh_storage_bytes();
        Ok(store)
    }

    /// Flushes WAL frames back into the primary SQLite database file on clean shutdown.
    pub fn checkpoint_wal(&self) {
        if self.db_path.is_none() {
            return;
        }
        if let Ok(conn) = self.conn.lock() {
            let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        }
    }

    pub fn open_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory().map_err(|e| e.to_string())?;
        let tantivy = ContentTantivy::open_or_ram(None, false).map_err(|e| e.to_string())?;
        let store = Self {
            conn: Arc::new(Mutex::new(conn)),
            tantivy: Arc::new(tantivy),
            db_path: None,
            tantivy_dir: None,
            cached_storage_bytes: Arc::new(AtomicU64::new(0)),
        };
        store.init_schema()?;
        Ok(store)
    }

    fn init_schema(&self) -> Result<(), String> {
        let conn = self.conn.lock().expect("intelli db lock");
        conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS indexed_documents (
                doc_id INTEGER PRIMARY KEY AUTOINCREMENT,
                path TEXT NOT NULL UNIQUE,
                file_name TEXT NOT NULL,
                file_kind TEXT NOT NULL,
                size_bytes INTEGER NOT NULL,
                modified_epoch INTEGER NOT NULL,
                fingerprint TEXT NOT NULL,
                extraction_version INTEGER NOT NULL,
                model_version TEXT NOT NULL,
                status TEXT NOT NULL,
                error_reason TEXT,
                page_count INTEGER NOT NULL DEFAULT 0,
                chunk_count INTEGER NOT NULL DEFAULT 0,
                ocr_jobs INTEGER NOT NULL DEFAULT 0,
                completed_pages INTEGER NOT NULL DEFAULT 0,
                updated_epoch INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS document_chunks (
                chunk_id INTEGER PRIMARY KEY AUTOINCREMENT,
                doc_id INTEGER NOT NULL REFERENCES indexed_documents(doc_id) ON DELETE CASCADE,
                chunk_index INTEGER NOT NULL,
                source_kind TEXT NOT NULL,
                page_number INTEGER,
                line_start INTEGER,
                content_text TEXT NOT NULL,
                embedding_f16 BLOB NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_doc_chunks_doc_id
                ON document_chunks(doc_id, chunk_index);

            CREATE TABLE IF NOT EXISTS indexing_queue (
                path TEXT PRIMARY KEY,
                size_bytes INTEGER NOT NULL,
                modified_epoch INTEGER NOT NULL,
                enqueued_epoch INTEGER NOT NULL
            );
            "#,
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn is_up_to_date(
        &self,
        path: &Path,
        size_bytes: u64,
        modified_epoch: i64,
        extraction_version: u32,
        model_version: &str,
    ) -> bool {
        let path_str = path.to_string_lossy();
        let conn = self.conn.lock().expect("intelli db lock");
        conn.query_row(
            r#"
            SELECT size_bytes, modified_epoch, extraction_version, model_version, status
            FROM indexed_documents
            WHERE path = ?1
            "#,
            params![path_str.as_ref()],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            },
        )
        .optional()
        .ok()
        .flatten()
        .is_some_and(|(sz, mtime, ex_v, mod_v, status)| {
            matches!(status.as_str(), "completed" | "failed")
                && sz as u64 == size_bytes
                && mtime == modified_epoch
                && ex_v as u32 == extraction_version
                && mod_v == model_version
        })
    }

    pub fn get_resume_page(&self, path: &Path, fingerprint: &str) -> usize {
        let path_str = path.to_string_lossy();
        let conn = self.conn.lock().expect("intelli db lock");
        conn.query_row(
            r#"
            SELECT fingerprint, status, completed_pages
            FROM indexed_documents
            WHERE path = ?1
            "#,
            params![path_str.as_ref()],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            },
        )
        .optional()
        .ok()
        .flatten()
        .and_then(|(fp, st, cp)| {
            if fp == fingerprint && st == "in_progress" && cp > 0 {
                Some(cp as usize)
            } else {
                None
            }
        })
        .unwrap_or(0)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn mark_in_progress(
        &self,
        path: &Path,
        file_kind: &str,
        size_bytes: u64,
        modified_epoch: i64,
        fingerprint: &str,
        extraction_version: u32,
        completed_pages: usize,
    ) -> Result<(), String> {
        let path_str = path.to_string_lossy().to_string();
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&path_str)
            .to_string();
        let now = now_epoch_secs();
        let conn = self.conn.lock().expect("intelli db lock");
        conn.execute(
            r#"
            INSERT INTO indexed_documents
                (path, file_name, file_kind, size_bytes, modified_epoch, fingerprint,
                 extraction_version, model_version, status, error_reason,
                 page_count, chunk_count, ocr_jobs, completed_pages, updated_epoch)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'in_progress', NULL, 0, 0, 0, ?9, ?10)
            ON CONFLICT(path) DO UPDATE SET
                size_bytes = excluded.size_bytes,
                modified_epoch = excluded.modified_epoch,
                fingerprint = excluded.fingerprint,
                extraction_version = excluded.extraction_version,
                model_version = excluded.model_version,
                status = 'in_progress',
                error_reason = NULL,
                completed_pages = excluded.completed_pages,
                updated_epoch = excluded.updated_epoch
            "#,
            params![
                path_str,
                file_name,
                file_kind,
                size_bytes as i64,
                modified_epoch,
                fingerprint,
                i64::from(extraction_version),
                SEMANTIC_MODEL_VERSION,
                completed_pages as i64,
                now
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn commit_indexed_document(
        &self,
        path: &Path,
        file_kind: &str,
        size_bytes: u64,
        modified_epoch: i64,
        fingerprint: &str,
        extraction_version: u32,
        page_count: usize,
        ocr_jobs: usize,
        chunks: &[ChunkToPersist],
    ) -> Result<(), String> {
        let path_str = path.to_string_lossy().to_string();
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&path_str)
            .to_string();
        let now = now_epoch_secs();

        {
            let mut conn = self.conn.lock().expect("intelli db lock");
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            tx.execute(
                r#"
                INSERT INTO indexed_documents
                    (path, file_name, file_kind, size_bytes, modified_epoch, fingerprint,
                     extraction_version, model_version, status, error_reason,
                     page_count, chunk_count, ocr_jobs, completed_pages, updated_epoch)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'completed', NULL, ?9, ?10, ?11, ?9, ?12)
                ON CONFLICT(path) DO UPDATE SET
                    file_name = excluded.file_name,
                    file_kind = excluded.file_kind,
                    size_bytes = excluded.size_bytes,
                    modified_epoch = excluded.modified_epoch,
                    fingerprint = excluded.fingerprint,
                    extraction_version = excluded.extraction_version,
                    model_version = excluded.model_version,
                    status = 'completed',
                    error_reason = NULL,
                    page_count = excluded.page_count,
                    chunk_count = excluded.chunk_count,
                    ocr_jobs = excluded.ocr_jobs,
                    completed_pages = excluded.completed_pages,
                    updated_epoch = excluded.updated_epoch
                "#,
                params![
                    path_str,
                    file_name,
                    file_kind,
                    size_bytes as i64,
                    modified_epoch,
                    fingerprint,
                    i64::from(extraction_version),
                    SEMANTIC_MODEL_VERSION,
                    page_count as i64,
                    chunks.len() as i64,
                    ocr_jobs as i64,
                    now
                ],
            )
            .map_err(|e| e.to_string())?;

            let doc_id: i64 = tx
                .query_row(
                    "SELECT doc_id FROM indexed_documents WHERE path = ?1",
                    params![path_str],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())?;

            tx.execute(
                "DELETE FROM document_chunks WHERE doc_id = ?1",
                params![doc_id],
            )
            .map_err(|e| e.to_string())?;

            {
                let mut stmt = tx
                    .prepare(
                        r#"
                        INSERT INTO document_chunks
                            (doc_id, chunk_index, source_kind, page_number, line_start, content_text, embedding_f16)
                        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                        "#,
                    )
                    .map_err(|e| e.to_string())?;

                for ch in chunks {
                    let blob = encode_f16_le(&ch.embedding);
                    stmt.execute(params![
                        doc_id,
                        ch.chunk_index as i64,
                        ch.source_kind.as_str(),
                        ch.page_number.map(i64::from),
                        ch.line_start.map(i64::from),
                        ch.content_text,
                        blob,
                    ])
                    .map_err(|e| e.to_string())?;
                }
            }

            tx.execute(
                "DELETE FROM indexing_queue WHERE path = ?1",
                params![path_str],
            )
            .map_err(|e| e.to_string())?;

            tx.commit().map_err(|e| e.to_string())?;
        }

        self.tantivy
            .replace_document_chunks(&path_str, &file_name, file_kind, chunks)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn mark_failed(
        &self,
        path: &Path,
        file_kind: &str,
        size_bytes: u64,
        modified_epoch: i64,
        reason: &str,
        extraction_version: u32,
    ) -> Result<(), String> {
        let path_str = path.to_string_lossy().to_string();
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&path_str)
            .to_string();
        let now = now_epoch_secs();
        let conn = self.conn.lock().expect("intelli db lock");
        conn.execute(
            r#"
            INSERT INTO indexed_documents
                (path, file_name, file_kind, size_bytes, modified_epoch, fingerprint,
                 extraction_version, model_version, status, error_reason,
                 page_count, chunk_count, ocr_jobs, completed_pages, updated_epoch)
            VALUES (?1, ?2, ?3, ?4, ?5, '', ?6, ?7, 'failed', ?8, 0, 0, 0, 0, ?9)
            ON CONFLICT(path) DO UPDATE SET
                size_bytes = excluded.size_bytes,
                modified_epoch = excluded.modified_epoch,
                status = 'failed',
                error_reason = excluded.error_reason,
                updated_epoch = excluded.updated_epoch
            "#,
            params![
                path_str,
                file_name,
                file_kind,
                size_bytes as i64,
                modified_epoch,
                i64::from(extraction_version),
                SEMANTIC_MODEL_VERSION,
                reason,
                now
            ],
        )
        .map_err(|e| e.to_string())?;
        let _ = conn.execute(
            "DELETE FROM indexing_queue WHERE path = ?1",
            params![path_str],
        );
        Ok(())
    }

    pub fn remove_paths(&self, paths: &[PathBuf]) -> Result<(), String> {
        if paths.is_empty() {
            return Ok(());
        }
        let strs: Vec<String> = paths
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        {
            let mut conn = self.conn.lock().expect("intelli db lock");
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            for p in &strs {
                let _ = tx.execute("DELETE FROM indexed_documents WHERE path = ?1", params![p]);
                let _ = tx.execute("DELETE FROM indexing_queue WHERE path = ?1", params![p]);
            }
            tx.commit().map_err(|e| e.to_string())?;
        }
        self.tantivy
            .delete_paths(&strs)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_all_indexed_paths(&self) -> Vec<PathBuf> {
        let conn = self.conn.lock().expect("intelli db lock");
        let Ok(mut stmt) = conn.prepare("SELECT path FROM indexed_documents") else {
            return Vec::new();
        };
        stmt.query_map([], |r| r.get::<_, String>(0))
            .ok()
            .map(|rows| rows.filter_map(Result::ok).map(PathBuf::from).collect())
            .unwrap_or_default()
    }

    pub fn enqueue_jobs(&self, jobs: &[QueuedJob], max_queue_cap: usize) -> Result<usize, String> {
        if jobs.is_empty() {
            return Ok(0);
        }
        let now = now_epoch_secs();
        let mut conn = self.conn.lock().expect("intelli db lock");
        let current_len: i64 = conn
            .query_row("SELECT COUNT(*) FROM indexing_queue", [], |r| r.get(0))
            .unwrap_or(0);
        let remaining_cap = (max_queue_cap as i64).saturating_sub(current_len).max(0) as usize;
        if remaining_cap == 0 {
            return Ok(0);
        }

        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let mut added = 0usize;
        {
            let mut stmt = tx
                .prepare(
                    r#"
                    INSERT OR IGNORE INTO indexing_queue (path, size_bytes, modified_epoch, enqueued_epoch)
                    VALUES (?1, ?2, ?3, ?4)
                    "#,
                )
                .map_err(|e| e.to_string())?;
            for job in jobs.iter().take(remaining_cap) {
                let ps = job.path.to_string_lossy().to_string();
                if stmt
                    .execute(params![ps, job.size_bytes as i64, job.modified_epoch, now])
                    .unwrap_or(0)
                    > 0
                {
                    added += 1;
                }
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(added)
    }

    pub fn pop_next_queued_job(&self) -> Option<QueuedJob> {
        let conn = self.conn.lock().expect("intelli db lock");
        let row = conn
            .query_row(
                "SELECT path, size_bytes, modified_epoch FROM indexing_queue ORDER BY enqueued_epoch ASC LIMIT 1",
                [],
                |r| {
                    Ok(QueuedJob {
                        path: PathBuf::from(r.get::<_, String>(0)?),
                        size_bytes: r.get::<_, i64>(1)?.max(0) as u64,
                        modified_epoch: r.get(2)?,
                    })
                },
            )
            .optional()
            .ok()
            .flatten()?;
        let _ = conn.execute(
            "DELETE FROM indexing_queue WHERE path = ?1",
            params![row.path.to_string_lossy().to_string()],
        );
        Some(row)
    }

    pub fn clear_all(&self) -> Result<(), String> {
        {
            let conn = self.conn.lock().expect("intelli db lock");
            conn.execute_batch(
                "DELETE FROM document_chunks; DELETE FROM indexed_documents; DELETE FROM indexing_queue;",
            )
            .map_err(|e| e.to_string())?;
        }
        self.tantivy.clear_all().map_err(|e| e.to_string())?;
        self.cached_storage_bytes.store(0, Ordering::Relaxed);
        Ok(())
    }

    pub fn search_content_tantivy(&self, query: &str, limit: usize) -> Vec<IntelliChunkHit> {
        self.tantivy.search(query, limit)
    }

    pub fn search_semantic(
        &self,
        query_vec: &[f32],
        limit: usize,
        min_cosine: f32,
        cfg: &IntelliSearchConfig,
    ) -> Vec<IntelliChunkHit> {
        if query_vec.is_empty() {
            return Vec::new();
        }
        let excluded_exts: HashSet<String> = cfg
            .excluded_extensions
            .iter()
            .map(|e| e.trim_start_matches('.').to_ascii_lowercase())
            .collect();

        // Stream (chunk_id, path, embedding_f16) without reading full content_text into memory until top-K.
        // Keep semantic search memory independent of the total indexed corpus.
        // The old implementation retained every chunk above the cosine
        // threshold before truncating, which could allocate millions of pairs.
        let keep_limit = limit.clamp(1, 512).saturating_mul(2);
        let prune_at = keep_limit.saturating_add(256);
        let mut top_candidates: Vec<(i64, f32)> = Vec::with_capacity(prune_at);
        let conn = self.conn.lock().expect("intelli db lock");
        {
            let Ok(mut stmt) = conn.prepare(
                r#"
                SELECT c.chunk_id, d.path, c.embedding_f16
                FROM document_chunks c
                JOIN indexed_documents d ON c.doc_id = d.doc_id
                WHERE d.status = 'completed' AND length(c.embedding_f16) > 0
                "#,
            ) else {
                return Vec::new();
            };

            let Ok(mut rows) = stmt.query([]) else {
                return Vec::new();
            };

            while let Ok(Some(row)) = rows.next() {
                let Ok(chunk_id) = row.get::<_, i64>(0) else {
                    continue;
                };
                let Ok(path_str) = row.get::<_, String>(1) else {
                    continue;
                };
                if !excluded_exts.is_empty()
                    && let Some(ext) = Path::new(&path_str)
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|s| s.to_ascii_lowercase())
                    && excluded_exts.contains(&ext)
                {
                    continue;
                }
                let Ok(blob) = row.get::<_, Vec<u8>>(2) else {
                    continue;
                };
                let sim = decode_f16_le_dot(query_vec, &blob);
                if sim >= min_cosine {
                    top_candidates.push((chunk_id, sim));
                    if top_candidates.len() >= prune_at {
                        top_candidates.sort_by(|a, b| b.1.total_cmp(&a.1));
                        top_candidates.truncate(keep_limit);
                    }
                }
            }
        }

        top_candidates.sort_by(|a, b| b.1.total_cmp(&a.1));
        top_candidates.truncate(keep_limit);

        let mut hits = Vec::with_capacity(top_candidates.len());
        let Ok(mut detail_stmt) = conn.prepare(
            r#"
            SELECT d.path, d.file_name, d.file_kind, c.source_kind, c.page_number, c.line_start, c.content_text
            FROM document_chunks c
            JOIN indexed_documents d ON c.doc_id = d.doc_id
            WHERE c.chunk_id = ?1
            "#,
        ) else {
            return Vec::new();
        };

        for (cid, score) in top_candidates {
            if let Ok(hit) = detail_stmt.query_row(params![cid], |r| {
                let p: String = r.get(0)?;
                let fnm: String = r.get(1)?;
                let fk: String = r.get(2)?;
                let sk: String = r.get(3)?;
                let pg: Option<i64> = r.get(4)?;
                let ln: Option<i64> = r.get(5)?;
                let txt: String = r.get(6)?;
                Ok(IntelliChunkHit {
                    path: PathBuf::from(p),
                    file_name: fnm,
                    file_kind: fk,
                    source_kind: ContentSourceKind::from_db(&sk),
                    page_number: pg.map(|v| v.max(1) as u32),
                    line_start: ln.map(|v| v.max(1) as u32),
                    content_text: txt,
                    score,
                })
            }) {
                hits.push(hit);
            }
        }
        hits
    }

    pub fn read_document_preview_text(&self, path: &Path, max_chars: usize) -> Option<String> {
        let ps = path.to_string_lossy();
        let conn = self.conn.lock().expect("intelli db lock");
        let mut stmt = conn
            .prepare(
                r#"
                SELECT c.page_number, c.content_text
                FROM document_chunks c
                JOIN indexed_documents d ON c.doc_id = d.doc_id
                WHERE d.path = ?1
                ORDER BY c.chunk_index ASC
                LIMIT 8
                "#,
            )
            .ok()?;
        let rows = stmt
            .query_map(params![ps.as_ref()], |r| {
                Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, String>(1)?))
            })
            .ok()?;
        let mut out = String::new();
        for item in rows.flatten() {
            if !out.is_empty() {
                out.push('\n');
            }
            if let Some(pg) = item.0 {
                out.push_str(&format!("[Page {pg}] "));
            }
            out.push_str(&item.1);
            if out.len() >= max_chars {
                break;
            }
        }
        if out.is_empty() {
            None
        } else {
            Some(out.chars().take(max_chars).collect())
        }
    }

    pub fn stats(&self) -> DbAggregateStats {
        let conn = self.conn.lock().expect("intelli db lock");
        Self::stats_from_conn(&conn)
    }

    pub fn try_stats(&self) -> Option<DbAggregateStats> {
        let conn = self.conn.try_lock().ok()?;
        Some(Self::stats_from_conn(&conn))
    }

    fn stats_from_conn(conn: &Connection) -> DbAggregateStats {
        let mut s = DbAggregateStats::default();
        if let Ok((docs, chunks, ocr, last)) = conn.query_row(
            r#"
            SELECT
                COUNT(*),
                COALESCE(SUM(chunk_count), 0),
                COALESCE(SUM(ocr_jobs), 0),
                MAX(updated_epoch)
            FROM indexed_documents
            WHERE status = 'completed'
            "#,
            [],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                ))
            },
        ) {
            s.total_indexed_documents = docs.max(0) as usize;
            s.semantic_chunks_created = chunks.max(0) as usize;
            s.ocr_jobs_completed = ocr.max(0) as usize;
            s.last_indexed_epoch = last;
        }

        if let Ok(mut stmt) = conn.prepare(
            "SELECT file_kind, COUNT(*) FROM indexed_documents WHERE status = 'completed' GROUP BY file_kind",
        ) && let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
        {
            for (fk, cnt) in rows.flatten() {
                match fk.as_str() {
                    "image" => s.images_processed = cnt.max(0) as usize,
                    "pdf" => s.pdfs_processed = cnt.max(0) as usize,
                    "text" => s.text_files_processed = cnt.max(0) as usize,
                    _ => {}
                }
            }
        }

        s.queued_jobs = conn
            .query_row("SELECT COUNT(*) FROM indexing_queue", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap_or(0)
            .max(0) as usize;

        if let Ok(mut stmt) = conn.prepare(
            r#"
            SELECT path, COALESCE(error_reason, 'Unknown error'), updated_epoch
            FROM indexed_documents
            WHERE status = 'failed'
            ORDER BY updated_epoch DESC
            LIMIT 25
            "#,
        ) && let Ok(rows) = stmt.query_map([], |r| {
            Ok(IntelliFailureRecord {
                path: r.get(0)?,
                reason: r.get(1)?,
                epoch_secs: r.get(2)?,
            })
        }) {
            s.failures = rows.flatten().collect();
        }

        s
    }

    pub fn storage_bytes(&self) -> u64 {
        self.cached_storage_bytes.load(Ordering::Relaxed)
    }

    /// Small, on-demand view of the queue and recent completions. Called only
    /// when the user opens IntelliSearch progress details.
    pub fn progress_details(
        &self,
        pending_offset: usize,
        pending_limit: usize,
        completed_limit: usize,
    ) -> IntelliProgressDetails {
        let conn = self.conn.lock().expect("intelli db lock");
        let pending_total = conn
            .query_row("SELECT COUNT(*) FROM indexing_queue", [], |row| {
                row.get::<_, i64>(0)
            })
            .unwrap_or(0)
            .max(0) as usize;
        let pending_page_size = pending_limit.clamp(1, 64);
        let pending_offset = if pending_total == 0 {
            0
        } else {
            pending_offset.min(((pending_total - 1) / pending_page_size) * pending_page_size)
        };
        let mut pending_files = Vec::new();
        if let Ok(mut stmt) = conn.prepare(
            "SELECT path FROM indexing_queue ORDER BY enqueued_epoch ASC, path ASC LIMIT ?1 OFFSET ?2",
        ) && let Ok(rows) = stmt.query_map([pending_page_size as i64, pending_offset as i64], |row| row.get::<_, String>(0)) {
            pending_files.extend(rows.flatten().map(PathBuf::from));
        }

        let mut recently_completed_files = Vec::new();
        if let Ok(mut stmt) = conn.prepare(
            "SELECT path FROM indexed_documents WHERE status = 'completed' ORDER BY updated_epoch DESC LIMIT ?1",
        ) && let Ok(rows) = stmt.query_map([completed_limit.min(20) as i64], |row| row.get::<_, String>(0)) {
            recently_completed_files.extend(rows.flatten().map(PathBuf::from));
        }
        IntelliProgressDetails {
            pending_files,
            pending_total,
            pending_offset,
            pending_page_size,
            recently_completed_files,
        }
    }

    pub fn refresh_storage_bytes(&self) {
        let mut total = 0u64;
        if let Some(p) = &self.db_path
            && let Ok(m) = std::fs::metadata(p)
        {
            total += m.len();
        }
        if let Some(d) = &self.tantivy_dir
            && d.exists()
        {
            for entry in walkdir::WalkDir::new(d).into_iter().flatten() {
                if let Ok(m) = entry.metadata()
                    && m.is_file()
                {
                    total += m.len();
                }
            }
        }
        self.cached_storage_bytes.store(total, Ordering::Relaxed);
    }
}

pub fn merge_chunk_hits_by_file(
    lexical: &[IntelliChunkHit],
    semantic: &[IntelliChunkHit],
) -> HashMap<PathBuf, Vec<IntelliChunkHit>> {
    let mut map: HashMap<PathBuf, Vec<IntelliChunkHit>> = HashMap::new();
    for hit in lexical.iter().chain(semantic.iter()) {
        map.entry(hit.path.clone()).or_default().push(hit.clone());
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persisted_documents_survive_reopen_after_checkpoint() {
        let base =
            std::env::temp_dir().join(format!("aqiro-intelli-reopen-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let db_path = base.join("intelli.db");
        let tantivy_dir = base.join("intelli_tantivy");

        let doc_path = base.join("report.txt");
        let chunk = ChunkToPersist {
            chunk_index: 0,
            source_kind: ContentSourceKind::TextFile,
            page_number: None,
            line_start: Some(1),
            content_text: "quarterly earnings summary".to_string(),
            embedding: vec![0.1, 0.2, 0.3],
        };

        {
            let store = IntelliStore::open(&db_path, &tantivy_dir).expect("open store");
            store
                .commit_indexed_document(
                    &doc_path,
                    "text",
                    64,
                    1_700_000_000,
                    "fp1",
                    1,
                    1,
                    0,
                    &[chunk],
                )
                .expect("commit doc");
            store.checkpoint_wal();
        }

        let ro = IntelliStore::open_read_only(&db_path, &tantivy_dir).expect("open read only");
        assert_eq!(ro.stats().total_indexed_documents, 1);
        assert_eq!(ro.search_content_tantivy("earnings", 5).len(), 1);
        drop(ro);

        let rw = IntelliStore::open(&db_path, &tantivy_dir).expect("reopen rw");
        assert_eq!(rw.stats().total_indexed_documents, 1);
        assert_eq!(rw.search_content_tantivy("quarterly", 5).len(), 1);

        let _ = std::fs::remove_dir_all(&base);
    }
}
