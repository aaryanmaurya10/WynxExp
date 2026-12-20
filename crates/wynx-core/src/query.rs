use serde::{Deserialize, Serialize};

/// Matching strategy for a search query.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SearchMode {
    /// Substring when query has no regex syntax, or fuzzy when toggled/needed.
    #[default]
    Auto,
    Fuzzy,
    Substring,
    Regex,
}

/// Filter to restrict hits to files or directories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum EntryTypeFilter {
    #[default]
    All,
    FilesOnly,
    DirsOnly,
}

/// Result ordering preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SortOrder {
    #[default]
    Relevance,
    NameAsc,
    SizeDesc,
    ModifiedDesc,
}

/// Structured query passed to the search engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchQuery {
    /// Raw user input before token extraction.
    pub raw: String,
    /// Primary filename pattern after stripping structured tokens (`ext:`, `in:`, `type:`).
    pub pattern: String,
    /// Lowercased extensions without leading dot (e.g. `["rs", "toml"]`).
    pub extensions: Vec<String>,
    /// Optional path prefix filter (case-insensitive substring/prefix on parent path).
    pub path_filter: Option<String>,
    pub entry_type: EntryTypeFilter,
    pub mode: SearchMode,
    pub case_sensitive: bool,
    pub include_hidden: bool,
    pub sort: SortOrder,
    pub limit: usize,
}

impl Default for SearchQuery {
    fn default() -> Self {
        Self {
            raw: String::new(),
            pattern: String::new(),
            extensions: Vec::new(),
            path_filter: None,
            entry_type: EntryTypeFilter::All,
            mode: SearchMode::Auto,
            case_sensitive: false,
            include_hidden: true,
            sort: SortOrder::Relevance,
            limit: 100,
        }
    }
}

impl SearchQuery {
    /// Parses inline search operators such as `ext:rs;toml`, `in:C:\Projects`, `type:dir`,
    /// `regex:...`, or `fuzzy:...` while preserving the remaining filename pattern.
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        let mut query = Self {
            raw: raw.to_string(),
            ..Self::default()
        };

        let mut remaining_tokens = Vec::new();
        for token in raw.split_whitespace() {
            if let Some(exts) = token.strip_prefix("ext:") {
                for ext in exts.split([',', ';']).filter(|e| !e.is_empty()) {
                    query
                        .extensions
                        .push(ext.trim_start_matches('.').to_ascii_lowercase());
                }
                continue;
            }
            if let Some(dir) = token.strip_prefix("in:") {
                if !dir.is_empty() {
                    query.path_filter = Some(dir.to_ascii_lowercase());
                }
                continue;
            }
            if let Some(kind) = token.strip_prefix("type:") {
                match kind.to_ascii_lowercase().as_str() {
                    "file" | "files" | "f" => query.entry_type = EntryTypeFilter::FilesOnly,
                    "dir" | "dirs" | "folder" | "d" => query.entry_type = EntryTypeFilter::DirsOnly,
                    _ => {}
                }
                continue;
            }
            if let Some(pat) = token.strip_prefix("regex:") {
                query.mode = SearchMode::Regex;
                if !pat.is_empty() {
                    remaining_tokens.push(pat);
                }
                continue;
            }
            if let Some(pat) = token.strip_prefix("fuzzy:") {
                query.mode = SearchMode::Fuzzy;
                if !pat.is_empty() {
                    remaining_tokens.push(pat);
                }
                continue;
            }
            remaining_tokens.push(token);
        }

        query.pattern = remaining_tokens.join(" ");
        query
    }

    #[must_use]
    pub fn with_limit(mut self, limit: usize) -> Self {
        self.limit = limit.max(1);
        self
    }

    #[must_use]
    pub fn with_mode(mut self, mode: SearchMode) -> Self {
        self.mode = mode;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_structured_operators() {
        let q = SearchQuery::parse("ext:rs,toml type:file in:C:\\Projects main");
        assert_eq!(q.extensions, vec!["rs", "toml"]);
        assert_eq!(q.entry_type, EntryTypeFilter::FilesOnly);
        assert_eq!(q.path_filter.as_deref(), Some("c:\\projects"));
        assert_eq!(q.pattern, "main");
        assert_eq!(q.mode, SearchMode::Auto);
    }

    #[test]
    fn parses_regex_and_fuzzy_prefixes() {
        let r = SearchQuery::parse("regex:^cargo.*\\.toml$");
        assert_eq!(r.mode, SearchMode::Regex);
        assert_eq!(r.pattern, "^cargo.*\\.toml$");

        let f = SearchQuery::parse("fuzzy:wnxind");
        assert_eq!(f.mode, SearchMode::Fuzzy);
        assert_eq!(f.pattern, "wnxind");
    }
}
