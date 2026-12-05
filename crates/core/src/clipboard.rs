use crate::error::Result;
use crate::storage::now_epoch_secs;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardEntryKind {
    Text,
    Image,
}

impl ClipboardEntryKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Image => "image",
        }
    }

    pub fn from_db(s: &str) -> Self {
        if s == "image" {
            Self::Image
        } else {
            Self::Text
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardEntry {
    pub id: i64,
    pub kind: ClipboardEntryKind,
    pub content_hash: String,
    pub text_content: Option<String>,
    pub image_path: Option<PathBuf>,
    pub image_width: u32,
    pub image_height: u32,
    pub extracted_text: Option<String>,
    pub pinned: bool,
    pub created_epoch_secs: i64,
    pub last_used_epoch_secs: i64,
}

#[derive(Clone)]
pub struct ClipboardStore {
    conn: Arc<Mutex<Connection>>,
    images_dir: PathBuf,
}

impl ClipboardStore {
    pub fn open(db_path: &Path, images_dir: &Path) -> Result<Self> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::create_dir_all(images_dir)?;
        let conn = Connection::open(db_path)?;
        let store = Self {
            conn: Arc::new(Mutex::new(conn)),
            images_dir: images_dir.to_path_buf(),
        };
        store.init_schema()?;
        Ok(store)
    }

    pub fn open_in_memory(images_dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(images_dir)?;
        let conn = Connection::open_in_memory()?;
        let store = Self {
            conn: Arc::new(Mutex::new(conn)),
            images_dir: images_dir.to_path_buf(),
        };
        store.init_schema()?;
        Ok(store)
    }

    fn init_schema(&self) -> Result<()> {
        let conn = self.conn.lock().expect("clipboard db lock");
        conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;

            CREATE TABLE IF NOT EXISTS clipboard_items (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                kind TEXT NOT NULL,
                content_hash TEXT NOT NULL UNIQUE,
                text_content TEXT,
                image_path TEXT,
                image_width INTEGER NOT NULL DEFAULT 0,
                image_height INTEGER NOT NULL DEFAULT 0,
                extracted_text TEXT,
                pinned INTEGER NOT NULL DEFAULT 0,
                created_epoch_secs INTEGER NOT NULL,
                last_used_epoch_secs INTEGER NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_clipboard_order
                ON clipboard_items(pinned DESC, last_used_epoch_secs DESC, id DESC);
            "#,
        )?;
        Ok(())
    }

    pub fn record_text(&self, text: &str, max_items: usize) -> Result<ClipboardEntry> {
        let hash = clipboard_hash_bytes(b"text:", text.as_bytes());
        let now = now_epoch_secs();
        let conn = self.conn.lock().expect("clipboard db lock");

        if let Some(existing_id) = conn
            .query_row(
                "SELECT id FROM clipboard_items WHERE content_hash = ?1",
                params![hash],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
        {
            conn.execute(
                "UPDATE clipboard_items SET last_used_epoch_secs = ?1 WHERE id = ?2",
                params![now, existing_id],
            )?;
            return fetch_by_id(&conn, existing_id);
        }

        conn.execute(
            r#"
            INSERT INTO clipboard_items
                (kind, content_hash, text_content, image_path, image_width, image_height,
                 extracted_text, pinned, created_epoch_secs, last_used_epoch_secs)
            VALUES ('text', ?1, ?2, NULL, 0, 0, NULL, 0, ?3, ?3)
            "#,
            params![hash, text, now],
        )?;
        let id = conn.last_insert_rowid();
        prune_unpinned(&conn, max_items)?;
        fetch_by_id(&conn, id)
    }

    pub fn record_image_png(
        &self,
        rgba_hash: &str,
        png_bytes: &[u8],
        width: u32,
        height: u32,
        max_items: usize,
    ) -> Result<ClipboardEntry> {
        let now = now_epoch_secs();
        let img_path = self.images_dir.join(format!("{rgba_hash}.png"));
        if !img_path.exists() {
            std::fs::create_dir_all(&self.images_dir)?;
            std::fs::write(&img_path, png_bytes)?;
        }
        let img_path_str = img_path.to_string_lossy().to_string();

        let conn = self.conn.lock().expect("clipboard db lock");
        if let Some(existing_id) = conn
            .query_row(
                "SELECT id FROM clipboard_items WHERE content_hash = ?1",
                params![rgba_hash],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
        {
            conn.execute(
                "UPDATE clipboard_items SET last_used_epoch_secs = ?1, image_path = COALESCE(image_path, ?2) WHERE id = ?3",
                params![now, img_path_str, existing_id],
            )?;
            return fetch_by_id(&conn, existing_id);
        }

        conn.execute(
            r#"
            INSERT INTO clipboard_items
                (kind, content_hash, text_content, image_path, image_width, image_height,
                 extracted_text, pinned, created_epoch_secs, last_used_epoch_secs)
            VALUES ('image', ?1, NULL, ?2, ?3, ?4, NULL, 0, ?5, ?5)
            "#,
            params![rgba_hash, img_path_str, width as i64, height as i64, now],
        )?;
        let id = conn.last_insert_rowid();
        prune_unpinned(&conn, max_items)?;
        fetch_by_id(&conn, id)
    }

    pub fn list_recent(&self, limit: usize) -> Result<Vec<ClipboardEntry>> {
        let conn = self.conn.lock().expect("clipboard db lock");
        let mut stmt = conn.prepare(
            r#"
            SELECT id, kind, content_hash, text_content, image_path,
                   image_width, image_height, extracted_text, pinned,
                   created_epoch_secs, last_used_epoch_secs
            FROM clipboard_items
            ORDER BY pinned DESC, last_used_epoch_secs DESC, id DESC
            LIMIT ?1
            "#,
        )?;
        let rows = stmt
            .query_map(params![limit.max(1) as i64], row_to_entry)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn set_extracted_text(&self, id: i64, extracted: &str) -> Result<()> {
        let conn = self.conn.lock().expect("clipboard db lock");
        conn.execute(
            "UPDATE clipboard_items SET extracted_text = ?1 WHERE id = ?2",
            params![extracted, id],
        )?;
        Ok(())
    }

    pub fn set_pinned(&self, id: i64, pinned: bool) -> Result<()> {
        let conn = self.conn.lock().expect("clipboard db lock");
        conn.execute(
            "UPDATE clipboard_items SET pinned = ?1 WHERE id = ?2",
            params![i64::from(pinned), id],
        )?;
        Ok(())
    }

    pub fn mark_used(&self, id: i64) -> Result<()> {
        let conn = self.conn.lock().expect("clipboard db lock");
        conn.execute(
            "UPDATE clipboard_items SET last_used_epoch_secs = ?1 WHERE id = ?2",
            params![now_epoch_secs(), id],
        )?;
        Ok(())
    }

    pub fn delete(&self, id: i64) -> Result<()> {
        let path_to_remove: Option<String> = {
            let conn = self.conn.lock().expect("clipboard db lock");
            let p = conn
                .query_row(
                    "SELECT image_path FROM clipboard_items WHERE id = ?1",
                    params![id],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            conn.execute("DELETE FROM clipboard_items WHERE id = ?1", params![id])?;
            p
        };
        if let Some(p) = path_to_remove {
            let _ = std::fs::remove_file(p);
        }
        Ok(())
    }

    pub fn clear_unpinned(&self) -> Result<()> {
        let removed_paths: Vec<String> = {
            let conn = self.conn.lock().expect("clipboard db lock");
            let mut stmt = conn.prepare(
                "SELECT image_path FROM clipboard_items WHERE pinned = 0 AND image_path IS NOT NULL",
            )?;
            let paths = stmt
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            conn.execute("DELETE FROM clipboard_items WHERE pinned = 0", [])?;
            paths
        };
        for p in removed_paths {
            let _ = std::fs::remove_file(p);
        }
        Ok(())
    }
}

fn fetch_by_id(conn: &Connection, id: i64) -> Result<ClipboardEntry> {
    let entry = conn.query_row(
        r#"
        SELECT id, kind, content_hash, text_content, image_path,
               image_width, image_height, extracted_text, pinned,
               created_epoch_secs, last_used_epoch_secs
        FROM clipboard_items
        WHERE id = ?1
        "#,
        params![id],
        row_to_entry,
    )?;
    Ok(entry)
}

fn row_to_entry(r: &rusqlite::Row<'_>) -> rusqlite::Result<ClipboardEntry> {
    let kind_str: String = r.get(1)?;
    let img_path_str: Option<String> = r.get(4)?;
    let w: i64 = r.get(5)?;
    let h: i64 = r.get(6)?;
    let pinned_int: i64 = r.get(8)?;
    Ok(ClipboardEntry {
        id: r.get(0)?,
        kind: ClipboardEntryKind::from_db(&kind_str),
        content_hash: r.get(2)?,
        text_content: r.get(3)?,
        image_path: img_path_str.map(PathBuf::from),
        image_width: w.max(0) as u32,
        image_height: h.max(0) as u32,
        extracted_text: r.get(7)?,
        pinned: pinned_int != 0,
        created_epoch_secs: r.get(9)?,
        last_used_epoch_secs: r.get(10)?,
    })
}

fn prune_unpinned(conn: &Connection, max_items: usize) -> Result<()> {
    let cap = max_items.max(10) as i64;
    let mut stmt = conn.prepare(
        r#"
        SELECT id, image_path FROM clipboard_items
        WHERE pinned = 0
        ORDER BY last_used_epoch_secs DESC, id DESC
        LIMIT -1 OFFSET ?1
        "#,
    )?;
    let stale: Vec<(i64, Option<String>)> = stmt
        .query_map(params![cap], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    for (id, img_path) in stale {
        conn.execute("DELETE FROM clipboard_items WHERE id = ?1", params![id])?;
        if let Some(p) = img_path {
            let _ = std::fs::remove_file(p);
        }
    }
    Ok(())
}

/// Fast 128-bit FNV-1a-style hash encoded as 32 lowercase hex characters.
pub fn clipboard_hash_bytes(domain: &[u8], payload: &[u8]) -> String {
    let mut h1: u64 = 0xcbf29ce484222325;
    let mut h2: u64 = 0x9e3779b97f4a7c15;
    for &b in domain.iter().chain(payload.iter()) {
        h1 ^= u64::from(b);
        h1 = h1.wrapping_mul(0x100000001b3);
        h2 ^= u64::from(b).wrapping_add(0x51);
        h2 = h2.wrapping_mul(0xff51afd7ed558ccd);
    }
    format!("{h1:016x}{h2:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_dedups_extracts_pins_and_deletes_clipboard_items() {
        let tmp = std::env::temp_dir().join(format!("aqiro-clip-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let store = ClipboardStore::open_in_memory(&tmp).expect("open store");

        let e1 = store.record_text("hello world", 50).expect("insert text");
        let e1_dup = store.record_text("hello world", 50).expect("dedup text");
        assert_eq!(e1.id, e1_dup.id);

        let img_hash = clipboard_hash_bytes(b"img:", b"fake-rgba");
        let img = store
            .record_image_png(&img_hash, b"PNG_BYTES", 320, 200, 50)
            .expect("insert image");
        assert_eq!(img.kind, ClipboardEntryKind::Image);
        assert!(img.image_path.as_ref().is_some_and(|p| p.exists()));

        store
            .set_extracted_text(img.id, "Extracted OCR text")
            .expect("set ocr text");
        store.set_pinned(e1.id, true).expect("pin");

        let items = store.list_recent(10).expect("list");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, e1.id);
        assert_eq!(
            items[1].extracted_text.as_deref(),
            Some("Extracted OCR text")
        );

        store.clear_unpinned().expect("clear unpinned");
        let remaining = store.list_recent(10).expect("list remaining");
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, e1.id);
        assert!(!img.image_path.as_ref().unwrap().exists());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
