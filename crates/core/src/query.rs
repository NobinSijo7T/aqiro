use crate::model::{IndexedEntry, ResultCategory};
use chrono::{Local, TimeZone};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CategoryFilter {
    All,
    Apps,
    Files,
    Folders,
    Docs,
    Images,
    Clipboard,
    Web,
    Commands,
    Settings,
    Developer,
}

impl CategoryFilter {
    pub fn from_prefix(prefix: &str) -> Option<Self> {
        match prefix.to_ascii_lowercase().as_str() {
            "app" | "apps" => Some(Self::Apps),
            "file" | "files" => Some(Self::Files),
            "dir" | "folder" | "folders" => Some(Self::Folders),
            "doc" | "docs" => Some(Self::Docs),
            "img" | "image" | "images" => Some(Self::Images),
            "clip" | "clipboard" => Some(Self::Clipboard),
            "web" => Some(Self::Web),
            "cmd" | "run" => Some(Self::Commands),
            "set" | "settings" => Some(Self::Settings),
            "dev" => Some(Self::Developer),
            _ => None,
        }
    }

    pub fn matches_category(self, category: ResultCategory) -> bool {
        match self {
            Self::All => true,
            Self::Apps => category == ResultCategory::Application,
            Self::Files => matches!(
                category,
                ResultCategory::File | ResultCategory::Document | ResultCategory::Image
            ),
            Self::Folders => category == ResultCategory::Folder,
            Self::Docs => category == ResultCategory::Document,
            Self::Images => category == ResultCategory::Image,
            Self::Clipboard => category == ResultCategory::Clipboard,
            Self::Web => category == ResultCategory::Web,
            Self::Commands => category == ResultCategory::Command,
            Self::Settings => category == ResultCategory::Settings,
            Self::Developer => category == ResultCategory::Developer,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileTypeFilter {
    Image,
    Document,
    Audio,
    Video,
    Archive,
    Code,
    Folder,
}

impl FileTypeFilter {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.to_ascii_lowercase().as_str() {
            "image" | "img" | "images" => Some(Self::Image),
            "doc" | "docs" | "document" | "documents" => Some(Self::Document),
            "audio" | "music" => Some(Self::Audio),
            "video" | "movie" => Some(Self::Video),
            "archive" | "zip" => Some(Self::Archive),
            "code" | "src" => Some(Self::Code),
            "folder" | "dir" | "directory" => Some(Self::Folder),
            _ => None,
        }
    }

    pub fn matches(self, is_dir: bool, ext: Option<&str>) -> bool {
        if self == Self::Folder {
            return is_dir;
        }
        if is_dir {
            return false;
        }
        let Some(ext) = ext else {
            return false;
        };
        let ext = ext.to_ascii_lowercase();
        match self {
            Self::Image => matches!(
                ext.as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tiff" | "tif" | "svg" | "ico"
            ),
            Self::Document => matches!(
                ext.as_str(),
                "pdf"
                    | "doc"
                    | "docx"
                    | "xls"
                    | "xlsx"
                    | "ppt"
                    | "pptx"
                    | "txt"
                    | "md"
                    | "rtf"
                    | "csv"
                    | "odt"
            ),
            Self::Audio => matches!(ext.as_str(), "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac"),
            Self::Video => matches!(ext.as_str(), "mp4" | "mkv" | "mov" | "avi" | "webm"),
            Self::Archive => matches!(ext.as_str(), "zip" | "tar" | "gz" | "7z" | "rar" | "xz"),
            Self::Code => matches!(
                ext.as_str(),
                "rs" | "py"
                    | "js"
                    | "ts"
                    | "tsx"
                    | "jsx"
                    | "c"
                    | "cpp"
                    | "h"
                    | "hpp"
                    | "go"
                    | "java"
                    | "cs"
                    | "toml"
                    | "json"
                    | "yaml"
                    | "yml"
                    | "xml"
                    | "html"
                    | "css"
                    | "sh"
                    | "ps1"
            ),
            Self::Folder => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeOp {
    Greater,
    GreaterEq,
    Less,
    LessEq,
    Eq,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SizeFilter {
    pub op: SizeOp,
    pub bytes: u64,
}

impl SizeFilter {
    pub fn parse(raw: &str) -> Option<Self> {
        let s = raw.trim();
        let (op, rest) = if let Some(r) = s.strip_prefix(">=") {
            (SizeOp::GreaterEq, r)
        } else if let Some(r) = s.strip_prefix("<=") {
            (SizeOp::LessEq, r)
        } else if let Some(r) = s.strip_prefix('>') {
            (SizeOp::Greater, r)
        } else if let Some(r) = s.strip_prefix('<') {
            (SizeOp::Less, r)
        } else if let Some(r) = s.strip_prefix('=') {
            (SizeOp::Eq, r)
        } else {
            (SizeOp::Eq, s)
        };

        let bytes = parse_byte_size(rest)?;
        Some(Self { op, bytes })
    }

    pub fn matches(self, size_bytes: u64) -> bool {
        match self.op {
            SizeOp::Greater => size_bytes > self.bytes,
            SizeOp::GreaterEq => size_bytes >= self.bytes,
            SizeOp::Less => size_bytes < self.bytes,
            SizeOp::LessEq => size_bytes <= self.bytes,
            SizeOp::Eq => size_bytes == self.bytes,
        }
    }
}

fn parse_byte_size(raw: &str) -> Option<u64> {
    let lower = raw.trim().to_ascii_lowercase();
    let (num_part, multiplier) = if let Some(n) = lower.strip_suffix("gb") {
        (n, 1024_u64 * 1024 * 1024)
    } else if let Some(n) = lower.strip_suffix("mb") {
        (n, 1024_u64 * 1024)
    } else if let Some(n) = lower.strip_suffix("kb") {
        (n, 1024_u64)
    } else if let Some(n) = lower.strip_suffix('b') {
        (n, 1_u64)
    } else {
        (lower.as_str(), 1_u64)
    };
    let val: u64 = num_part.trim().parse().ok()?;
    val.checked_mul(multiplier)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModifiedFilter {
    Today,
    Yesterday,
    LastDays(i64),
}

impl ModifiedFilter {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "today" => Some(Self::Today),
            "yesterday" => Some(Self::Yesterday),
            "last7days" | "7d" | "week" => Some(Self::LastDays(7)),
            "last30days" | "30d" | "month" => Some(Self::LastDays(30)),
            other => other
                .strip_prefix("last")
                .and_then(|r| r.strip_suffix("days"))
                .and_then(|n| n.parse::<i64>().ok())
                .map(|days| Self::LastDays(days.max(1))),
        }
    }

    pub fn cutoff_epoch(self, now_epoch_secs: i64) -> (i64, Option<i64>) {
        let now_local = Local
            .timestamp_opt(now_epoch_secs, 0)
            .single()
            .unwrap_or_else(Local::now);
        let start_of_today = now_local
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .and_then(|dt| Local.from_local_datetime(&dt).single())
            .map(|dt| dt.timestamp())
            .unwrap_or(now_epoch_secs - 86_400);

        match self {
            Self::Today => (start_of_today, None),
            Self::Yesterday => (start_of_today - 86_400, Some(start_of_today)),
            Self::LastDays(days) => (now_epoch_secs - days * 86_400, None),
        }
    }

    pub fn matches(self, modified_epoch_secs: i64, now_epoch_secs: i64) -> bool {
        let (min_ts, max_ts) = self.cutoff_epoch(now_epoch_secs);
        modified_epoch_secs >= min_ts && max_ts.is_none_or(|max| modified_epoch_secs < max)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryAtom {
    Term(String),
    Wildcard(String),
    Phrase(String),
    Ext(String),
    FileType(FileTypeFilter),
    PathContains(String),
    Size(SizeFilter),
    Modified(ModifiedFilter),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryExpr {
    MatchAll,
    Atom(QueryAtom),
    Not(Box<QueryExpr>),
    And(Vec<QueryExpr>),
    Or(Vec<QueryExpr>),
}

impl QueryExpr {
    pub fn has_or(&self) -> bool {
        match self {
            Self::Or(_) => true,
            Self::Not(inner) => inner.has_or(),
            Self::And(items) => items.iter().any(Self::has_or),
            Self::MatchAll | Self::Atom(_) => false,
        }
    }

    pub fn collect_positive_text_terms(&self, out: &mut Vec<String>) {
        match self {
            Self::MatchAll | Self::Not(_) => {}
            Self::Atom(QueryAtom::Term(t)) | Self::Atom(QueryAtom::Phrase(t)) => {
                out.push(t.clone());
            }
            Self::Atom(_) => {}
            Self::And(items) | Self::Or(items) => {
                for item in items {
                    item.collect_positive_text_terms(out);
                }
            }
        }
    }

    pub fn has_file_filters(&self) -> bool {
        match self {
            Self::MatchAll => false,
            Self::Atom(atom) => matches!(
                atom,
                QueryAtom::Ext(_)
                    | QueryAtom::FileType(_)
                    | QueryAtom::PathContains(_)
                    | QueryAtom::Size(_)
                    | QueryAtom::Modified(_)
            ),
            Self::Not(inner) => inner.has_file_filters(),
            Self::And(items) | Self::Or(items) => items.iter().any(Self::has_file_filters),
        }
    }

    pub fn evaluate_entry<F>(
        &self,
        entry: &IndexedEntry,
        now_epoch_secs: i64,
        text_matcher: &F,
    ) -> bool
    where
        F: Fn(&str, &str, bool) -> bool,
    {
        match self {
            Self::MatchAll => true,
            Self::Not(inner) => !inner.evaluate_entry(entry, now_epoch_secs, text_matcher),
            Self::And(items) => items
                .iter()
                .all(|item| item.evaluate_entry(entry, now_epoch_secs, text_matcher)),
            Self::Or(items) => items
                .iter()
                .any(|item| item.evaluate_entry(entry, now_epoch_secs, text_matcher)),
            Self::Atom(atom) => match atom {
                QueryAtom::Term(term) => text_matcher(term, &entry.name, false),
                QueryAtom::Wildcard(pat) => text_matcher(pat, &entry.name, true),
                QueryAtom::Phrase(phrase) => {
                    let full_lower = entry.path.to_string_lossy().to_ascii_lowercase();
                    entry.name_lower.contains(phrase) || full_lower.contains(phrase)
                }
                QueryAtom::Ext(ext) => entry.extension.as_deref() == Some(ext.as_str()),
                QueryAtom::FileType(ft) => ft.matches(entry.is_dir, entry.extension.as_deref()),
                QueryAtom::PathContains(sub) => entry
                    .path
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .contains(sub),
                QueryAtom::Size(sf) => !entry.is_dir && sf.matches(entry.size_bytes),
                QueryAtom::Modified(mf) => mf.matches(entry.modified_epoch_secs, now_epoch_secs),
            },
        }
    }

    pub fn evaluate_text<F>(&self, candidate: &str, text_matcher: &F) -> bool
    where
        F: Fn(&str, &str, bool) -> bool,
    {
        match self {
            Self::MatchAll => true,
            Self::Not(inner) => !inner.evaluate_text(candidate, text_matcher),
            Self::And(items) => items
                .iter()
                .all(|item| item.evaluate_text(candidate, text_matcher)),
            Self::Or(items) => items
                .iter()
                .any(|item| item.evaluate_text(candidate, text_matcher)),
            Self::Atom(atom) => match atom {
                QueryAtom::Term(term) => text_matcher(term, candidate, false),
                QueryAtom::Wildcard(pat) => text_matcher(pat, candidate, true),
                QueryAtom::Phrase(phrase) => candidate.to_ascii_lowercase().contains(phrase),
                _ => false,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchQuery {
    pub raw: String,
    pub text: String,
    pub expr: QueryExpr,
    pub exact_phrases: Vec<String>,
    pub exclusions: Vec<String>,
    pub category: CategoryFilter,
    pub extensions: Vec<String>,
    pub excluded_extensions: Vec<String>,
    pub file_types: Vec<FileTypeFilter>,
    pub path_contains: Vec<String>,
    pub size: Option<SizeFilter>,
    pub modified: Option<ModifiedFilter>,
    pub has_wildcard: bool,
}

impl SearchQuery {
    pub fn is_effectively_empty(&self) -> bool {
        matches!(self.expr, QueryExpr::MatchAll) && self.category == CategoryFilter::All
    }

    pub fn has_file_filters(&self) -> bool {
        self.expr.has_file_filters()
            || !self.extensions.is_empty()
            || !self.excluded_extensions.is_empty()
            || !self.file_types.is_empty()
            || !self.path_contains.is_empty()
            || self.size.is_some()
            || self.modified.is_some()
    }

    pub fn positive_terms(&self) -> Vec<String> {
        let mut terms = Vec::new();
        self.expr.collect_positive_text_terms(&mut terms);
        terms
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum LexToken {
    LParen,
    RParen,
    And,
    Or,
    Not,
    Negated(String),
    Quoted(String),
    Word(String),
}

pub struct QueryParser;

impl QueryParser {
    pub fn parse(raw: &str, active_tab: CategoryFilter) -> SearchQuery {
        let mut category = active_tab;
        let lex_tokens = lex_query(raw, &mut category);

        let mut text_terms = Vec::new();
        let mut exact_phrases = Vec::new();
        let mut exclusions = Vec::new();
        let mut extensions = Vec::new();
        let mut excluded_extensions = Vec::new();
        let mut file_types = Vec::new();
        let mut path_contains = Vec::new();
        let mut size = None;
        let mut modified = None;

        for tok in &lex_tokens {
            match tok {
                LexToken::Quoted(p) if !p.is_empty() => {
                    exact_phrases.push(p.to_ascii_lowercase());
                }
                LexToken::Negated(neg) => {
                    if let Some(ext) = neg.strip_prefix("ext:") {
                        if !ext.is_empty() {
                            excluded_extensions
                                .push(ext.trim_start_matches('.').to_ascii_lowercase());
                        }
                    } else if !neg.is_empty() {
                        exclusions.push(neg.to_ascii_lowercase());
                    }
                }
                LexToken::Word(w) => {
                    if let Some(atom) = parse_word_atom(w) {
                        match &atom {
                            QueryAtom::Term(t) | QueryAtom::Wildcard(t) => {
                                text_terms.push(t.clone())
                            }
                            QueryAtom::Ext(ext) => extensions.push(ext.clone()),
                            QueryAtom::FileType(ft) => file_types.push(*ft),
                            QueryAtom::PathContains(p) => path_contains.push(p.clone()),
                            QueryAtom::Size(sf) => size = Some(*sf),
                            QueryAtom::Modified(mf) => modified = Some(*mf),
                            QueryAtom::Phrase(_) => {}
                        }
                    }
                }
                _ => {}
            }
        }

        let mut parser = ExprParser {
            tokens: &lex_tokens,
            pos: 0,
        };
        let expr = parser.parse_expr().unwrap_or(QueryExpr::MatchAll);
        let text = text_terms.join(" ").trim().to_string();
        let has_wildcard = text.contains('*') || text.contains('?');

        SearchQuery {
            raw: raw.to_string(),
            text,
            expr,
            exact_phrases,
            exclusions,
            category,
            extensions,
            excluded_extensions,
            file_types,
            path_contains,
            size,
            modified,
            has_wildcard,
        }
    }
}

struct ExprParser<'a> {
    tokens: &'a [LexToken],
    pos: usize,
}

impl<'a> ExprParser<'a> {
    fn peek(&self) -> Option<&'a LexToken> {
        self.tokens.get(self.pos)
    }

    fn bump(&mut self) -> Option<&'a LexToken> {
        let tok = self.tokens.get(self.pos);
        if tok.is_some() {
            self.pos += 1;
        }
        tok
    }

    fn parse_expr(&mut self) -> Option<QueryExpr> {
        self.parse_or()
    }

    fn parse_or(&mut self) -> Option<QueryExpr> {
        let mut items = Vec::new();
        items.push(self.parse_and()?);
        while matches!(self.peek(), Some(LexToken::Or)) {
            self.bump();
            if let Some(rhs) = self.parse_and() {
                items.push(rhs);
            }
        }
        if items.len() == 1 {
            items.pop()
        } else {
            Some(QueryExpr::Or(items))
        }
    }

    fn parse_and(&mut self) -> Option<QueryExpr> {
        let mut items = Vec::new();
        items.push(self.parse_not()?);
        loop {
            match self.peek() {
                Some(LexToken::And) => {
                    self.bump();
                    if let Some(rhs) = self.parse_not() {
                        items.push(rhs);
                    }
                }
                Some(LexToken::Or | LexToken::RParen) | None => break,
                Some(_) => {
                    if let Some(rhs) = self.parse_not() {
                        items.push(rhs);
                    } else {
                        break;
                    }
                }
            }
        }
        if items.len() == 1 {
            items.pop()
        } else {
            Some(QueryExpr::And(items))
        }
    }

    fn parse_not(&mut self) -> Option<QueryExpr> {
        if matches!(self.peek(), Some(LexToken::Not)) {
            self.bump();
            let inner = self.parse_not()?;
            return Some(QueryExpr::Not(Box::new(inner)));
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Option<QueryExpr> {
        while let Some(tok) = self.peek() {
            match tok {
                LexToken::LParen => {
                    self.bump();
                    let inner = self.parse_expr();
                    if matches!(self.peek(), Some(LexToken::RParen)) {
                        self.bump();
                    }
                    if inner.is_some() {
                        return inner;
                    }
                }
                LexToken::RParen => {
                    self.bump();
                    return None;
                }
                LexToken::Or | LexToken::And => {
                    self.bump();
                }
                LexToken::Not => {
                    return self.parse_not();
                }
                LexToken::Quoted(phrase) => {
                    self.bump();
                    if !phrase.is_empty() {
                        return Some(QueryExpr::Atom(QueryAtom::Phrase(
                            phrase.to_ascii_lowercase(),
                        )));
                    }
                }
                LexToken::Negated(neg) => {
                    self.bump();
                    if let Some(atom) = parse_word_atom(neg) {
                        return Some(QueryExpr::Not(Box::new(QueryExpr::Atom(atom))));
                    }
                }
                LexToken::Word(w) => {
                    self.bump();
                    if let Some(atom) = parse_word_atom(w) {
                        return Some(QueryExpr::Atom(atom));
                    }
                }
            }
        }
        None
    }
}

fn parse_word_atom(word: &str) -> Option<QueryAtom> {
    if word.is_empty() {
        return None;
    }
    if let Some((key, rest)) = word.split_once(':') {
        match key.to_ascii_lowercase().as_str() {
            "ext" => {
                let clean = rest.trim_start_matches('.').to_ascii_lowercase();
                if !clean.is_empty() {
                    return Some(QueryAtom::Ext(clean));
                }
            }
            "type" => {
                if let Some(ft) = FileTypeFilter::parse(rest) {
                    return Some(QueryAtom::FileType(ft));
                }
            }
            "path" | "in" => {
                if !rest.is_empty() {
                    return Some(QueryAtom::PathContains(rest.to_ascii_lowercase()));
                }
            }
            "size" => {
                if let Some(sf) = SizeFilter::parse(rest) {
                    return Some(QueryAtom::Size(sf));
                }
            }
            "modified" | "mod" => {
                if let Some(mf) = ModifiedFilter::parse(rest) {
                    return Some(QueryAtom::Modified(mf));
                }
            }
            _ => {}
        }
    }

    if word.contains('*') || word.contains('?') {
        Some(QueryAtom::Wildcard(word.to_string()))
    } else {
        Some(QueryAtom::Term(word.to_string()))
    }
}

fn lex_query(input: &str, category: &mut CategoryFilter) -> Vec<LexToken> {
    let mut raw_tokens = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;

    for ch in input.chars() {
        if ch == '"' {
            if in_quotes {
                in_quotes = false;
                raw_tokens.push((std::mem::take(&mut current), true));
            } else {
                if !current.is_empty() {
                    raw_tokens.push((std::mem::take(&mut current), false));
                }
                in_quotes = true;
            }
        } else if in_quotes {
            current.push(ch);
        } else if ch == '(' || ch == ')' {
            if !current.is_empty() {
                raw_tokens.push((std::mem::take(&mut current), false));
            }
            raw_tokens.push((ch.to_string(), false));
        } else if ch.is_whitespace() {
            if !current.is_empty() {
                raw_tokens.push((std::mem::take(&mut current), false));
            }
        } else {
            current.push(ch);
        }
    }
    if !current.is_empty() {
        raw_tokens.push((current, in_quotes));
    }

    let mut out = Vec::new();
    for (val, is_quoted) in raw_tokens {
        if is_quoted {
            if !val.is_empty() {
                out.push(LexToken::Quoted(val));
            }
            continue;
        }
        match val.as_str() {
            "(" => out.push(LexToken::LParen),
            ")" => out.push(LexToken::RParen),
            "AND" | "&&" => out.push(LexToken::And),
            "OR" | "||" => out.push(LexToken::Or),
            "NOT" => out.push(LexToken::Not),
            _ => {
                if let Some(neg) = val.strip_prefix('-') {
                    if !neg.is_empty() {
                        out.push(LexToken::Negated(neg.to_string()));
                    }
                    continue;
                }
                if let Some((key, rest)) = val.split_once(':')
                    && let Some(cat) = CategoryFilter::from_prefix(key)
                {
                    *category = cat;
                    if !rest.is_empty() {
                        out.push(LexToken::Word(rest.to_string()));
                    }
                    continue;
                }
                out.push(LexToken::Word(val));
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn sample_entry(name: &str, ext: Option<&str>, size_bytes: u64) -> IndexedEntry {
        IndexedEntry {
            path: PathBuf::from(format!("/home/user/documents/{name}")),
            name: name.to_string(),
            name_lower: name.to_ascii_lowercase(),
            parent_display: "/home/user/documents".to_string(),
            extension: ext.map(str::to_string),
            is_dir: false,
            size_bytes,
            modified_epoch_secs: chrono::Local::now().timestamp(),
        }
    }

    #[test]
    fn parses_category_prefix_and_filters() {
        let q = QueryParser::parse(
            "file:report ext:pdf size:>10mb modified:last7days path:documents -draft",
            CategoryFilter::All,
        );
        assert_eq!(q.category, CategoryFilter::Files);
        assert_eq!(q.text, "report");
        assert_eq!(q.extensions, vec!["pdf"]);
        assert_eq!(
            q.size,
            Some(SizeFilter {
                op: SizeOp::Greater,
                bytes: 10 * 1024 * 1024
            })
        );
        assert_eq!(q.modified, Some(ModifiedFilter::LastDays(7)));
        assert_eq!(q.path_contains, vec!["documents"]);
        assert_eq!(q.exclusions, vec!["draft"]);
    }

    #[test]
    fn parses_exact_phrases_and_wildcards() {
        let q = QueryParser::parse("\"annual report\" *.pdf", CategoryFilter::All);
        assert_eq!(q.exact_phrases, vec!["annual report"]);
        assert_eq!(q.text, "*.pdf");
        assert!(q.has_wildcard);
    }

    #[test]
    fn evaluates_boolean_and_or_not_parentheses() {
        let q = QueryParser::parse(
            "(report OR summary) AND (ext:pdf OR ext:md) -draft",
            CategoryFilter::All,
        );
        assert!(q.expr.has_or());

        let matcher = |pat: &str, cand: &str, _wc: bool| {
            cand.to_ascii_lowercase()
                .contains(&pat.to_ascii_lowercase())
        };
        let now = chrono::Local::now().timestamp();

        let good_pdf = sample_entry("annual_report_2026.pdf", Some("pdf"), 1024);
        let good_md = sample_entry("q3_summary.md", Some("md"), 1024);
        let excluded_draft = sample_entry("report_draft.pdf", Some("pdf"), 1024);
        let wrong_ext = sample_entry("report.txt", Some("txt"), 1024);

        assert!(q.expr.evaluate_entry(&good_pdf, now, &matcher));
        assert!(q.expr.evaluate_entry(&good_md, now, &matcher));
        assert!(!q.expr.evaluate_entry(&excluded_draft, now, &matcher));
        assert!(!q.expr.evaluate_entry(&wrong_ext, now, &matcher));
    }
}
