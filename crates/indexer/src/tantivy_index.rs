use aqiro_core::{FileTypeFilter, IndexedEntry, QueryAtom, QueryExpr, SearchQuery, SizeOp};
use std::ops::Bound;
use std::path::Path;
use std::sync::Mutex;
use tantivy::collector::TopDocs;
use tantivy::query::{AllQuery, BooleanQuery, Occur, PhraseQuery, Query, RangeQuery, TermQuery};
use tantivy::schema::{
    FAST, Field, INDEXED, IndexRecordOption, OwnedValue, STORED, STRING, Schema, TEXT,
    TantivyDocument, Value,
};
use tantivy::{Index, IndexReader, IndexWriter, ReloadPolicy, Term};

pub struct TantivyFileStore {
    reader: IndexReader,
    writer: Mutex<IndexWriter>,
    f_path: Field,
    f_name: Field,
    f_name_split: Field,
    f_parent: Field,
    f_extension: Field,
    f_is_dir: Field,
    f_size_bytes: Field,
    f_modified_epoch: Field,
}

impl TantivyFileStore {
    pub fn open_or_ram(index_dir: Option<&Path>) -> tantivy::Result<Self> {
        let mut sb = Schema::builder();
        let f_path = sb.add_text_field("path", STRING | STORED);
        let f_name = sb.add_text_field("name", TEXT | STORED);
        let f_name_split = sb.add_text_field("name_split", TEXT);
        let f_parent = sb.add_text_field("parent", TEXT | STORED);
        let f_extension = sb.add_text_field("extension", STRING | STORED);
        let f_is_dir = sb.add_u64_field("is_dir", INDEXED | STORED);
        let f_size_bytes = sb.add_u64_field("size_bytes", FAST | STORED);
        let f_modified_epoch = sb.add_i64_field("modified_epoch", FAST | STORED);
        let schema = sb.build();

        let index = match index_dir {
            Some(dir) if std::fs::create_dir_all(dir).is_ok() => Index::open_or_create(
                tantivy::directory::MmapDirectory::open(dir)?,
                schema.clone(),
            )
            .unwrap_or_else(|err| {
                tracing::warn!(?err, "falling back to in-memory tantivy index");
                Index::create_in_ram(schema.clone())
            }),
            _ => Index::create_in_ram(schema.clone()),
        };

        let writer = index.writer_with_num_threads(1, 15_000_000)?;
        let reader = index
            .reader_builder()
            .reload_policy(ReloadPolicy::Manual)
            .try_into()?;

        Ok(Self {
            reader,
            writer: Mutex::new(writer),
            f_path,
            f_name,
            f_name_split,
            f_parent,
            f_extension,
            f_is_dir,
            f_size_bytes,
            f_modified_epoch,
        })
    }

    fn build_doc(&self, entry: &IndexedEntry) -> TantivyDocument {
        let mut doc = TantivyDocument::default();
        let path_str = entry.path.to_string_lossy();
        let split_tokens = tokenize_filename(&entry.name);
        doc.add_text(self.f_path, path_str.as_ref());
        doc.add_text(self.f_name, &entry.name);
        doc.add_text(self.f_name_split, &split_tokens);
        doc.add_text(self.f_parent, &entry.parent_display);
        if let Some(ext) = &entry.extension {
            doc.add_text(self.f_extension, ext);
        }
        doc.add_u64(self.f_is_dir, u64::from(entry.is_dir));
        doc.add_u64(self.f_size_bytes, entry.size_bytes);
        doc.add_i64(self.f_modified_epoch, entry.modified_epoch_secs);
        doc
    }

    pub fn replace_all(&self, entries: &[IndexedEntry]) -> tantivy::Result<()> {
        let mut writer = self.writer.lock().expect("tantivy writer lock poisoned");
        writer.delete_all_documents()?;
        for entry in entries {
            writer.add_document(self.build_doc(entry))?;
        }
        writer.commit()?;
        self.reader.reload()?;
        Ok(())
    }

    pub fn apply_batch(
        &self,
        upserts: &[IndexedEntry],
        removals: &[std::path::PathBuf],
    ) -> tantivy::Result<()> {
        if upserts.is_empty() && removals.is_empty() {
            return Ok(());
        }
        let mut writer = self.writer.lock().expect("tantivy writer lock poisoned");
        for path in removals {
            let key = path.to_string_lossy();
            writer.delete_term(Term::from_field_text(self.f_path, key.as_ref()));
        }
        for entry in upserts {
            let key = entry.path.to_string_lossy();
            writer.delete_term(Term::from_field_text(self.f_path, key.as_ref()));
            writer.add_document(self.build_doc(entry))?;
        }
        writer.commit()?;
        self.reader.reload()?;
        Ok(())
    }

    pub fn num_docs(&self) -> u64 {
        self.reader.searcher().num_docs()
    }

    pub fn search(
        &self,
        query: &SearchQuery,
        now_epoch_secs: i64,
        limit: usize,
    ) -> tantivy::Result<Vec<IndexedEntry>> {
        let searcher = self.reader.searcher();
        let Some(t_query) = self.compile_expr(&query.expr, now_epoch_secs) else {
            return Ok(Vec::new());
        };
        let top_docs = searcher.search(
            &t_query,
            &TopDocs::with_limit(limit.max(1)).order_by_score(),
        )?;
        let mut out = Vec::with_capacity(top_docs.len());
        for (_score, addr) in top_docs {
            let doc: TantivyDocument = searcher.doc(addr)?;
            if let Some(entry) = self.doc_to_entry(&doc) {
                out.push(entry);
            }
        }
        Ok(out)
    }

    fn doc_to_entry(&self, doc: &TantivyDocument) -> Option<IndexedEntry> {
        let path_str = doc.get_first(self.f_path)?.as_str()?;
        let name = doc.get_first(self.f_name)?.as_str()?.to_string();
        let parent_display = doc
            .get_first(self.f_parent)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let extension = doc
            .get_first(self.f_extension)
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let is_dir = doc
            .get_first(self.f_is_dir)
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            != 0;
        let size_bytes = doc
            .get_first(self.f_size_bytes)
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let modified_epoch_secs = doc
            .get_first(self.f_modified_epoch)
            .and_then(|v| v.as_i64())
            .unwrap_or(0);

        Some(IndexedEntry {
            path: std::path::PathBuf::from(path_str),
            name_lower: name.to_ascii_lowercase(),
            name,
            parent_display,
            extension,
            is_dir,
            size_bytes,
            modified_epoch_secs,
        })
    }

    fn compile_expr(&self, expr: &QueryExpr, now_epoch_secs: i64) -> Option<Box<dyn Query>> {
        match expr {
            QueryExpr::MatchAll => Some(Box::new(AllQuery)),
            QueryExpr::Atom(atom) => self.compile_atom(atom, now_epoch_secs),
            QueryExpr::Not(inner) => {
                let inner_q = self.compile_expr(inner, now_epoch_secs)?;
                Some(Box::new(BooleanQuery::new(vec![
                    (Occur::Must, Box::new(AllQuery)),
                    (Occur::MustNot, inner_q),
                ])))
            }
            QueryExpr::And(items) => {
                let mut clauses = Vec::new();
                for item in items {
                    if let QueryExpr::Not(inner) = item {
                        if let Some(q) = self.compile_expr(inner, now_epoch_secs) {
                            clauses.push((Occur::MustNot, q));
                        }
                    } else if let Some(q) = self.compile_expr(item, now_epoch_secs) {
                        clauses.push((Occur::Must, q));
                    }
                }
                if clauses.is_empty() {
                    None
                } else {
                    if !clauses.iter().any(|(occ, _)| *occ == Occur::Must) {
                        clauses.push((Occur::Must, Box::new(AllQuery)));
                    }
                    Some(Box::new(BooleanQuery::new(clauses)))
                }
            }
            QueryExpr::Or(items) => {
                let mut clauses = Vec::new();
                for item in items {
                    if let Some(q) = self.compile_expr(item, now_epoch_secs) {
                        clauses.push((Occur::Should, q));
                    }
                }
                if clauses.is_empty() {
                    None
                } else {
                    Some(Box::new(BooleanQuery::new(clauses)))
                }
            }
        }
    }

    fn compile_atom(&self, atom: &QueryAtom, now_epoch_secs: i64) -> Option<Box<dyn Query>> {
        match atom {
            QueryAtom::Term(term) => {
                let tokens = tokenize_filename(term);
                let mut sub = Vec::new();
                for tok in tokens.split_whitespace() {
                    let t_name = Term::from_field_text(self.f_name, tok);
                    let t_split = Term::from_field_text(self.f_name_split, tok);
                    let or_q = BooleanQuery::new(vec![
                        (
                            Occur::Should,
                            Box::new(TermQuery::new(t_name, IndexRecordOption::Basic)),
                        ),
                        (
                            Occur::Should,
                            Box::new(TermQuery::new(t_split, IndexRecordOption::Basic)),
                        ),
                    ]);
                    sub.push((Occur::Must, Box::new(or_q) as Box<dyn Query>));
                }
                if sub.is_empty() {
                    None
                } else if sub.len() == 1 {
                    Some(sub.remove(0).1)
                } else {
                    Some(Box::new(BooleanQuery::new(sub)))
                }
            }
            QueryAtom::Wildcard(_) => Some(Box::new(AllQuery)),
            QueryAtom::Phrase(phrase) => {
                let words: Vec<Term> = tokenize_filename(phrase)
                    .split_whitespace()
                    .map(|w| Term::from_field_text(self.f_name_split, w))
                    .collect();
                match words.len() {
                    0 => None,
                    1 => Some(Box::new(TermQuery::new(
                        words[0].clone(),
                        IndexRecordOption::Basic,
                    ))),
                    _ => Some(Box::new(PhraseQuery::new(words))),
                }
            }
            QueryAtom::Ext(ext) => {
                let term = Term::from_field_text(self.f_extension, ext);
                Some(Box::new(TermQuery::new(term, IndexRecordOption::Basic)))
            }
            QueryAtom::FileType(ft) => {
                if *ft == FileTypeFilter::Folder {
                    let term = Term::from_field_u64(self.f_is_dir, 1);
                    return Some(Box::new(TermQuery::new(term, IndexRecordOption::Basic)));
                }
                let exts: &[&str] = match ft {
                    FileTypeFilter::Image => &[
                        "png", "jpg", "jpeg", "gif", "webp", "bmp", "tiff", "tif", "svg", "ico",
                    ],
                    FileTypeFilter::Document => &[
                        "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "md", "rtf",
                        "csv", "odt",
                    ],
                    FileTypeFilter::Audio => &["mp3", "wav", "flac", "ogg", "m4a", "aac"],
                    FileTypeFilter::Video => &["mp4", "mkv", "mov", "avi", "webm"],
                    FileTypeFilter::Archive => &["zip", "tar", "gz", "7z", "rar", "xz"],
                    FileTypeFilter::Code => &[
                        "rs", "py", "js", "ts", "tsx", "jsx", "c", "cpp", "h", "hpp", "go", "java",
                        "cs", "toml", "json", "yaml", "yml", "xml", "html", "css", "sh", "ps1",
                    ],
                    FileTypeFilter::Folder => &[],
                };
                let clauses: Vec<(Occur, Box<dyn Query>)> = exts
                    .iter()
                    .map(|ext| {
                        let term = Term::from_field_text(self.f_extension, ext);
                        (
                            Occur::Should,
                            Box::new(TermQuery::new(term, IndexRecordOption::Basic))
                                as Box<dyn Query>,
                        )
                    })
                    .collect();
                Some(Box::new(BooleanQuery::new(clauses)))
            }
            QueryAtom::PathContains(sub) => {
                let tokens: Vec<_> = tokenize_filename(sub)
                    .split_whitespace()
                    .map(|t| {
                        let term = Term::from_field_text(self.f_parent, t);
                        (
                            Occur::Must,
                            Box::new(TermQuery::new(term, IndexRecordOption::Basic))
                                as Box<dyn Query>,
                        )
                    })
                    .collect();
                if tokens.is_empty() {
                    Some(Box::new(AllQuery))
                } else {
                    Some(Box::new(BooleanQuery::new(tokens)))
                }
            }
            QueryAtom::Size(sf) => {
                let (lower, upper) = match sf.op {
                    SizeOp::Greater => (Bound::Excluded(sf.bytes), Bound::Unbounded),
                    SizeOp::GreaterEq => (Bound::Included(sf.bytes), Bound::Unbounded),
                    SizeOp::Less => (Bound::Unbounded, Bound::Excluded(sf.bytes)),
                    SizeOp::LessEq => (Bound::Unbounded, Bound::Included(sf.bytes)),
                    SizeOp::Eq => (Bound::Included(sf.bytes), Bound::Included(sf.bytes)),
                };
                let lower_val = match lower {
                    Bound::Included(v) => {
                        Bound::Included(Term::from_field_u64(self.f_size_bytes, v))
                    }
                    Bound::Excluded(v) => {
                        Bound::Excluded(Term::from_field_u64(self.f_size_bytes, v))
                    }
                    Bound::Unbounded => Bound::Unbounded,
                };
                let upper_val = match upper {
                    Bound::Included(v) => {
                        Bound::Included(Term::from_field_u64(self.f_size_bytes, v))
                    }
                    Bound::Excluded(v) => {
                        Bound::Excluded(Term::from_field_u64(self.f_size_bytes, v))
                    }
                    Bound::Unbounded => Bound::Unbounded,
                };
                let is_file = TermQuery::new(
                    Term::from_field_u64(self.f_is_dir, 0),
                    IndexRecordOption::Basic,
                );
                let range_q = RangeQuery::new(lower_val, upper_val);
                Some(Box::new(BooleanQuery::new(vec![
                    (Occur::Must, Box::new(is_file)),
                    (Occur::Must, Box::new(range_q)),
                ])))
            }
            QueryAtom::Modified(mf) => {
                let (min_ts, max_ts) = mf.cutoff_epoch(now_epoch_secs);
                let lower = Bound::Included(Term::from_field_i64(self.f_modified_epoch, min_ts));
                let upper = match max_ts {
                    Some(max) => Bound::Excluded(Term::from_field_i64(self.f_modified_epoch, max)),
                    None => Bound::Unbounded,
                };
                Some(Box::new(RangeQuery::new(lower, upper)))
            }
        }
    }
}

pub fn tokenize_filename(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 8);
    let mut prev_lower = false;
    for ch in raw.chars() {
        if ch.is_alphanumeric() {
            if ch.is_uppercase() && prev_lower {
                out.push(' ');
            }
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            prev_lower = ch.is_lowercase();
        } else {
            out.push(' ');
            prev_lower = false;
        }
    }
    out
}

#[allow(dead_code)]
fn _assert_owned_value_used(_v: OwnedValue) {}
