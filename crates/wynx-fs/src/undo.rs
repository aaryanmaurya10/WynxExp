use std::path::PathBuf;

/// Reversible filesystem mutation stored on the Undo/Redo stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UndoAction {
    Rename {
        old_path: PathBuf,
        new_path: PathBuf,
    },
    Move {
        /// `(original_path, moved_path)`
        pairs: Vec<(PathBuf, PathBuf)>,
    },
    Copy {
        created: Vec<PathBuf>,
    },
    CreateDir {
        path: PathBuf,
    },
    CreateFile {
        path: PathBuf,
    },
}

impl UndoAction {
    #[must_use]
    pub fn description(&self) -> String {
        match self {
            Self::Rename { old_path, new_path } => {
                let a = old_path.file_name().and_then(|s| s.to_str()).unwrap_or("");
                let b = new_path.file_name().and_then(|s| s.to_str()).unwrap_or("");
                format!("Rename {a} -> {b}")
            }
            Self::Move { pairs } => format!("Move {} item(s)", pairs.len()),
            Self::Copy { created } => format!("Copy {} item(s)", created.len()),
            Self::CreateDir { path } => format!(
                "New folder {}",
                path.file_name().and_then(|s| s.to_str()).unwrap_or("")
            ),
            Self::CreateFile { path } => format!(
                "New file {}",
                path.file_name().and_then(|s| s.to_str()).unwrap_or("")
            ),
        }
    }
}

/// Bounded history stack for file operations.
#[derive(Debug)]
pub struct UndoStack {
    undo: Vec<UndoAction>,
    redo: Vec<UndoAction>,
    max_depth: usize,
}

impl Default for UndoStack {
    fn default() -> Self {
        Self::new(64)
    }
}

impl UndoStack {
    #[must_use]
    pub fn new(max_depth: usize) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            max_depth: max_depth.max(1),
        }
    }

    pub fn push(&mut self, action: UndoAction) {
        self.redo.clear();
        if self.undo.len() >= self.max_depth {
            self.undo.remove(0);
        }
        self.undo.push(action);
    }

    pub fn pop_undo(&mut self) -> Option<UndoAction> {
        self.undo.pop()
    }

    pub fn push_redo(&mut self, action: UndoAction) {
        self.redo.push(action);
    }

    pub fn pop_redo(&mut self) -> Option<UndoAction> {
        self.redo.pop()
    }

    pub fn push_undo_without_clearing_redo(&mut self, action: UndoAction) {
        if self.undo.len() >= self.max_depth {
            self.undo.remove(0);
        }
        self.undo.push(action);
    }

    #[must_use]
    pub fn undo_label(&self) -> Option<String> {
        self.undo.last().map(UndoAction::description)
    }

    #[must_use]
    pub fn redo_label(&self) -> Option<String> {
        self.redo.last().map(UndoAction::description)
    }
}
