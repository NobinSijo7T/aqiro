use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

#[derive(Debug, Clone)]
pub struct FuzzyMatch {
    pub score: f64,
    pub indices: Vec<usize>,
}

pub struct CompiledFuzzy {
    pattern_lower: String,
    pattern: Pattern,
    matcher: Matcher,
    buf: Vec<char>,
    indices_buf: Vec<u32>,
}

impl CompiledFuzzy {
    pub fn new(pattern_str: &str) -> Self {
        let pattern = Pattern::new(
            pattern_str,
            CaseMatching::Smart,
            Normalization::Smart,
            AtomKind::Fuzzy,
        );
        Self {
            pattern_lower: pattern_str.trim().to_ascii_lowercase(),
            pattern,
            matcher: Matcher::new(Config::DEFAULT),
            buf: Vec::with_capacity(128),
            indices_buf: Vec::with_capacity(32),
        }
    }

    pub fn matches(&mut self, candidate: &str) -> bool {
        if self.pattern_lower.is_empty() {
            return true;
        }
        self.buf.clear();
        let haystack = Utf32Str::new(candidate, &mut self.buf);
        self.pattern.score(haystack, &mut self.matcher).is_some()
    }

    pub fn score_with_indices(&mut self, candidate: &str) -> Option<FuzzyMatch> {
        if self.pattern_lower.is_empty() {
            return Some(FuzzyMatch {
                score: 1.0,
                indices: Vec::new(),
            });
        }
        self.buf.clear();
        self.indices_buf.clear();
        let haystack = Utf32Str::new(candidate, &mut self.buf);
        let score = self
            .pattern
            .indices(haystack, &mut self.matcher, &mut self.indices_buf)?;

        self.indices_buf.sort_unstable();
        self.indices_buf.dedup();

        let mut bonus = 0.0;
        let cand_lower = candidate.to_ascii_lowercase();
        if cand_lower == self.pattern_lower {
            bonus += 120.0;
        } else if cand_lower.starts_with(&self.pattern_lower) {
            bonus += 60.0;
        }

        Some(FuzzyMatch {
            score: (score as f64) + bonus,
            indices: self.indices_buf.iter().map(|&i| i as usize).collect(),
        })
    }
}

pub fn fuzzy_match_text(pattern_str: &str, candidate: &str) -> Option<FuzzyMatch> {
    let mut compiled = CompiledFuzzy::new(pattern_str);
    compiled.score_with_indices(candidate)
}

pub fn matches_wildcard(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_ascii_lowercase().chars().collect();
    let t: Vec<char> = text.to_ascii_lowercase().chars().collect();
    wildcard_dp(&p, &t)
}

fn wildcard_dp(p: &[char], t: &[char]) -> bool {
    let (m, n) = (p.len(), t.len());
    let mut dp = vec![vec![false; n + 1]; m + 1];
    dp[0][0] = true;
    for i in 1..=m {
        if p[i - 1] == '*' {
            dp[i][0] = dp[i - 1][0];
        }
    }
    for i in 1..=m {
        for j in 1..=n {
            if p[i - 1] == '*' {
                dp[i][j] = dp[i - 1][j] || dp[i][j - 1];
            } else if p[i - 1] == '?' || p[i - 1] == t[j - 1] {
                dp[i][j] = dp[i - 1][j - 1];
            }
        }
    }
    dp[m][n]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_match_scores_exact_and_prefix_higher() {
        let exact = fuzzy_match_text("code", "code").expect("exact");
        let fuzzy = fuzzy_match_text("code", "Visual Studio Code").expect("fuzzy");
        assert!(exact.score > fuzzy.score);
        assert!(!fuzzy.indices.is_empty());
    }

    #[test]
    fn wildcard_matches_globs() {
        assert!(matches_wildcard("*.pdf", "annual_report.PDF"));
        assert!(matches_wildcard("rep?rt.*", "report.docx"));
        assert!(!matches_wildcard("*.png", "report.pdf"));
    }
}
