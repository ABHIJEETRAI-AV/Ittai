//! Generated tool index loader. The host and launcher read this one file.

use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::tool::{SpecError, ToolSpec};

/// Current index format version.
pub const INDEX_VERSION: u32 = 1;

/// The generated index embedded into host and launcher binaries.
pub const EMBEDDED_INDEX: &str = include_str!("../../../assets/index/tools.json");

/// One generated list of tool specs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolIndex {
    /// Index format version.
    pub version: u32,
    /// All tools, built-in and plugin.
    pub tools: Vec<ToolSpec>,
}

/// Index loading errors.
#[derive(Debug)]
pub enum IndexError {
    /// The file could not be read.
    Io(std::io::Error),
    /// The JSON is malformed.
    Json(serde_json::Error),
    /// The index version is not supported.
    UnsupportedVersion(u32),
    /// Two tools share an id.
    DuplicateId(String),
    /// A tool spec is invalid.
    InvalidSpec(SpecError),
}

impl fmt::Display for IndexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "cannot read tool index: {error}"),
            Self::Json(error) => write!(f, "invalid tool index JSON: {error}"),
            Self::UnsupportedVersion(version) => {
                write!(f, "unsupported tool index version {version}")
            }
            Self::DuplicateId(id) => write!(f, "tool index contains duplicate id `{id}`"),
            Self::InvalidSpec(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for IndexError {}

impl From<std::io::Error> for IndexError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for IndexError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<SpecError> for IndexError {
    fn from(error: SpecError) -> Self {
        Self::InvalidSpec(error)
    }
}

impl ToolIndex {
    /// Parse and validate an index from JSON.
    pub fn from_json(text: &str) -> Result<Self, IndexError> {
        let index: Self = serde_json::from_str(text)?;
        if index.version != INDEX_VERSION {
            return Err(IndexError::UnsupportedVersion(index.version));
        }
        index.validate()?;
        Ok(index)
    }

    /// Load and validate an index from a file.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, IndexError> {
        let text = std::fs::read_to_string(path)?;
        Self::from_json(&text)
    }

    /// Load the index embedded at build time from `assets/index/tools.json`.
    pub fn embedded() -> Result<Self, IndexError> {
        Self::from_json(EMBEDDED_INDEX)
    }

    /// Serialize to the compact one-line index format.
    pub fn to_compact_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }

    /// Find one tool by id.
    pub fn get(&self, id: &str) -> Option<&ToolSpec> {
        self.tools.iter().find(|tool| tool.id == id)
    }

    /// Check versions, ids and required fields.
    pub fn validate(&self) -> Result<(), IndexError> {
        let mut seen = std::collections::HashSet::new();
        for tool in &self.tools {
            if !seen.insert(tool.id.as_str()) {
                return Err(IndexError::DuplicateId(tool.id.clone()));
            }
            tool.validate()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::{LaunchTarget, ToolCapabilities, ToolCategory, ToolOrigin, ToolSpec};

    fn spec(id: &str) -> ToolSpec {
        ToolSpec {
            id: id.into(),
            name: "Sample".into(),
            short_description: "Sample tool".into(),
            long_description: String::new(),
            category: ToolCategory::System,
            keywords: vec![],
            icon: "star".into(),
            launch: LaunchTarget {
                binary: "ittai-tools-core".into(),
                args: vec!["run".into(), id.into()],
            },
            file_types: vec![],
            quick_actions: vec![],
            capabilities: ToolCapabilities::default(),
            single_instance: false,
            origin: ToolOrigin::Builtin,
        }
    }

    #[test]
    fn loads_compact_json() {
        let index = ToolIndex {
            version: INDEX_VERSION,
            tools: vec![spec("one")],
        };
        let compact = index.to_compact_json().unwrap();
        assert!(!compact.contains('\n'));
        let parsed = ToolIndex::from_json(&compact).unwrap();
        assert_eq!(parsed, index);
        assert_eq!(parsed.get("one").unwrap().id, "one");
        assert!(parsed.get("missing").is_none());
    }

    #[test]
    fn rejects_bad_indexes() {
        let bad_version = r#"{"version":99,"tools":[]}"#;
        assert!(matches!(
            ToolIndex::from_json(bad_version).unwrap_err(),
            IndexError::UnsupportedVersion(99)
        ));

        let duplicate = format!(
            r#"{{"version":1,"tools":[{},{}]}}"#,
            serde_json::to_string(&spec("dup")).unwrap(),
            serde_json::to_string(&spec("dup")).unwrap()
        );
        assert!(matches!(
            ToolIndex::from_json(&duplicate).unwrap_err(),
            IndexError::DuplicateId(_)
        ));

        let mut invalid = spec("broken");
        invalid.icon.clear();
        let json = serde_json::to_string(&ToolIndex {
            version: INDEX_VERSION,
            tools: vec![invalid],
        })
        .unwrap();
        assert!(matches!(
            ToolIndex::from_json(&json).unwrap_err(),
            IndexError::InvalidSpec(_)
        ));
    }

    #[test]
    fn embedded_index_is_valid() {
        let index = ToolIndex::embedded().unwrap();
        assert_eq!(index.version, INDEX_VERSION);
        // The generated file is compared against the real specs by the tool
        // pack tests, so it must at least load and validate here.
        for tool in &index.tools {
            tool.validate().unwrap();
        }
    }
}
