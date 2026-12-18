//! Multi-project isolation registry and deterministic `SaveStatus` state machine (`F1.3`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ids::{ClientId, ProjectId};
use crate::ops::{Command, CoreError, Document, Op};

/// Persistence status for an individual project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SaveStatus {
    /// Local document state hash matches the latest persisted hash.
    Saved,
    /// Local document has edits not yet acknowledged by persistence.
    UnsavedChanges,
    /// Persistence write is currently in flight.
    Saving,
    /// Last persistence attempt failed and needs retry.
    SaveError,
}

/// Project-scoped replicated operation envelope preventing cross-project leakage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectEnvelope {
    /// Target project identifier.
    pub project_id: ProjectId,
    /// Deterministic document operation.
    pub op: Op,
}

/// Read-only projection of a project's metadata and saved status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSummary {
    /// Project identifier.
    pub id: ProjectId,
    /// Human-readable project title.
    pub name: String,
    /// Current persistence state.
    pub save_status: SaveStatus,
    /// Live deterministic scene hash.
    pub state_hash: u64,
    /// Count of visible nodes in the project.
    pub node_count: usize,
}

/// Isolated project state pairing a [`Document`] with its persisted hash and [`SaveStatus`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectEntry {
    /// Unique project identifier.
    pub id: ProjectId,
    /// Human-readable project title.
    pub name: String,
    /// Isolated CRDT document.
    pub doc: Document,
    /// Latest hash confirmed persisted on durable storage.
    pub persisted_hash: u64,
    /// Current save state.
    pub save_status: SaveStatus,
}

impl ProjectEntry {
    /// Creates a new saved project initialized for `client_id`.
    #[must_use]
    pub fn new(id: ProjectId, name: String, client_id: ClientId) -> Self {
        let doc = Document::new(client_id);
        let initial_hash = doc.state_hash();
        Self {
            id,
            name,
            doc,
            persisted_hash: initial_hash,
            save_status: SaveStatus::Saved,
        }
    }

    /// Dispatches a local [`Command`] and updates [`SaveStatus`] deterministically.
    ///
    /// # Errors
    /// Returns [`CoreError`] if command validation fails.
    pub fn dispatch(&mut self, command: &Command) -> Result<ProjectEnvelope, CoreError> {
        let op = self.doc.dispatch(command)?;
        self.recompute_dirty_status();
        Ok(ProjectEnvelope {
            project_id: self.id.clone(),
            op,
        })
    }

    /// Applies an incoming [`ProjectEnvelope`] iff its `project_id` matches this project.
    ///
    /// # Errors
    /// Returns [`CoreError::ProjectMismatch`] on cross-project envelopes or validation errors.
    pub fn apply_envelope(&mut self, envelope: &ProjectEnvelope) -> Result<bool, CoreError> {
        if envelope.project_id != self.id {
            return Err(CoreError::ProjectMismatch);
        }
        let applied = self.doc.apply_op(&envelope.op)?;
        if applied {
            self.recompute_dirty_status();
        }
        Ok(applied)
    }

    /// Begins or nests a local transaction on this project's document.
    pub fn begin_transaction(&mut self) {
        self.doc.begin_transaction();
    }

    /// Commits the active local transaction on this project's document.
    pub fn commit_transaction(&mut self) -> bool {
        self.doc.commit_transaction()
    }

    /// Undoes the latest local transaction and returns compensating envelopes.
    ///
    /// # Errors
    /// Returns [`CoreError`] if compensating operations fail validation.
    pub fn undo(&mut self) -> Result<Vec<ProjectEnvelope>, CoreError> {
        let ops = self.doc.undo()?;
        if !ops.is_empty() {
            self.recompute_dirty_status();
        }
        Ok(ops
            .into_iter()
            .map(|op| ProjectEnvelope {
                project_id: self.id.clone(),
                op,
            })
            .collect())
    }

    /// Redoes the most recently undone local transaction and returns compensating envelopes.
    ///
    /// # Errors
    /// Returns [`CoreError`] if compensating operations fail validation.
    pub fn redo(&mut self) -> Result<Vec<ProjectEnvelope>, CoreError> {
        let ops = self.doc.redo()?;
        if !ops.is_empty() {
            self.recompute_dirty_status();
        }
        Ok(ops
            .into_iter()
            .map(|op| ProjectEnvelope {
                project_id: self.id.clone(),
                op,
            })
            .collect())
    }

    /// Transitions status to [`SaveStatus::Saving`] when persistence begins.
    pub fn mark_saving(&mut self) {
        self.save_status = SaveStatus::Saving;
    }

    /// Records a durable persistence acknowledgment for `acked_hash`.
    ///
    /// If additional local edits occurred while saving, status transitions back to
    /// [`SaveStatus::UnsavedChanges`] instead of falsely reporting [`SaveStatus::Saved`].
    pub fn ack_persisted(&mut self, acked_hash: u64) {
        self.persisted_hash = acked_hash;
        self.recompute_dirty_status();
    }

    /// Records a persistence failure.
    pub fn mark_save_error(&mut self) {
        self.save_status = SaveStatus::SaveError;
    }

    /// Returns a read-only summary snapshot for UI and API responses.
    #[must_use]
    pub fn summary(&self) -> ProjectSummary {
        ProjectSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            save_status: self.save_status,
            state_hash: self.doc.state_hash(),
            node_count: self.doc.scene.visible_nodes().len(),
        }
    }

    fn recompute_dirty_status(&mut self) {
        if self.doc.state_hash() == self.persisted_hash {
            self.save_status = SaveStatus::Saved;
        } else {
            self.save_status = SaveStatus::UnsavedChanges;
        }
    }
}

/// Deterministic multi-project workspace managing isolated [`ProjectEntry`] instances.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceStore {
    client_id: ClientId,
    projects: BTreeMap<ProjectId, ProjectEntry>,
    active_project: Option<ProjectId>,
}

impl WorkspaceStore {
    /// Creates an empty multi-project workspace for `client_id`.
    #[must_use]
    pub const fn new(client_id: ClientId) -> Self {
        Self {
            client_id,
            projects: BTreeMap::new(),
            active_project: None,
        }
    }

    /// Creates and activates a new project with a validated [`ProjectId`].
    ///
    /// # Errors
    /// Returns [`CoreError::InvalidProjectId`] or [`CoreError::DuplicateProject`].
    pub fn create_project(&mut self, raw_id: &str, name: &str) -> Result<&ProjectEntry, CoreError> {
        let id = ProjectId::parse(raw_id).ok_or(CoreError::InvalidProjectId)?;
        if self.projects.contains_key(&id) {
            return Err(CoreError::DuplicateProject);
        }
        let clean_name = if name.trim().is_empty() {
            id.as_str().to_string()
        } else {
            name.trim().to_string()
        };
        let entry = ProjectEntry::new(id.clone(), clean_name, self.client_id);
        self.projects.insert(id.clone(), entry);
        self.active_project = Some(id.clone());
        self.projects.get(&id).ok_or(CoreError::ProjectNotFound)
    }

    /// Switches the active project without altering any project's state or save status.
    ///
    /// # Errors
    /// Returns [`CoreError::ProjectNotFound`] if the project does not exist.
    pub fn select_project(&mut self, id: &ProjectId) -> Result<&ProjectEntry, CoreError> {
        if !self.projects.contains_key(id) {
            return Err(CoreError::ProjectNotFound);
        }
        self.active_project = Some(id.clone());
        self.projects.get(id).ok_or(CoreError::ProjectNotFound)
    }

    /// Returns the currently active project ID, if any.
    #[must_use]
    pub fn active_project_id(&self) -> Option<&ProjectId> {
        self.active_project.as_ref()
    }

    /// Returns an immutable reference to a project by ID.
    #[must_use]
    pub fn get(&self, id: &ProjectId) -> Option<&ProjectEntry> {
        self.projects.get(id)
    }

    /// Returns a mutable reference to a project by ID.
    pub fn get_mut(&mut self, id: &ProjectId) -> Option<&mut ProjectEntry> {
        self.projects.get_mut(id)
    }

    /// Dispatches `command` against `project_id`, leaving all other projects untouched.
    ///
    /// # Errors
    /// Returns [`CoreError::ProjectNotFound`] or command validation errors.
    pub fn dispatch(
        &mut self,
        project_id: &ProjectId,
        command: &Command,
    ) -> Result<ProjectEnvelope, CoreError> {
        let entry = self
            .projects
            .get_mut(project_id)
            .ok_or(CoreError::ProjectNotFound)?;
        entry.dispatch(command)
    }

    /// Routes an incoming [`ProjectEnvelope`] strictly to its matching project.
    ///
    /// # Errors
    /// Returns [`CoreError::ProjectNotFound`] or envelope application errors.
    pub fn apply_envelope(&mut self, envelope: &ProjectEnvelope) -> Result<bool, CoreError> {
        let entry = self
            .projects
            .get_mut(&envelope.project_id)
            .ok_or(CoreError::ProjectNotFound)?;
        entry.apply_envelope(envelope)
    }

    /// Begins a local transaction in `project_id`.
    ///
    /// # Errors
    /// Returns [`CoreError::ProjectNotFound`] if the project does not exist.
    pub fn begin_transaction(&mut self, project_id: &ProjectId) -> Result<(), CoreError> {
        let entry = self
            .projects
            .get_mut(project_id)
            .ok_or(CoreError::ProjectNotFound)?;
        entry.begin_transaction();
        Ok(())
    }

    /// Commits the active local transaction in `project_id`.
    ///
    /// # Errors
    /// Returns [`CoreError::ProjectNotFound`] if the project does not exist.
    pub fn commit_transaction(&mut self, project_id: &ProjectId) -> Result<bool, CoreError> {
        let entry = self
            .projects
            .get_mut(project_id)
            .ok_or(CoreError::ProjectNotFound)?;
        Ok(entry.commit_transaction())
    }

    /// Undoes the latest local transaction in `project_id`.
    ///
    /// # Errors
    /// Returns [`CoreError::ProjectNotFound`] or core undo errors.
    pub fn undo(&mut self, project_id: &ProjectId) -> Result<Vec<ProjectEnvelope>, CoreError> {
        let entry = self
            .projects
            .get_mut(project_id)
            .ok_or(CoreError::ProjectNotFound)?;
        entry.undo()
    }

    /// Redoes the latest undone local transaction in `project_id`.
    ///
    /// # Errors
    /// Returns [`CoreError::ProjectNotFound`] or core redo errors.
    pub fn redo(&mut self, project_id: &ProjectId) -> Result<Vec<ProjectEnvelope>, CoreError> {
        let entry = self
            .projects
            .get_mut(project_id)
            .ok_or(CoreError::ProjectNotFound)?;
        entry.redo()
    }

    /// Returns deterministic ordered summaries for all projects.
    #[must_use]
    pub fn summaries(&self) -> Vec<ProjectSummary> {
        self.projects.values().map(ProjectEntry::summary).collect()
    }

    /// Deletes `id` and keeps at least one project so the workspace never becomes empty.
    ///
    /// # Errors
    /// Returns [`CoreError::ProjectNotFound`] if the project does not exist.
    pub fn delete_project(&mut self, id: &ProjectId) -> Result<(), CoreError> {
        if self.projects.remove(id).is_none() {
            return Err(CoreError::ProjectNotFound);
        }
        if self.active_project.as_ref() == Some(id) {
            self.active_project = self.projects.keys().next().cloned();
        }
        if self.projects.is_empty() {
            let _ = self.create_project("proj-1", "Project 1");
        }
        Ok(())
    }
}
