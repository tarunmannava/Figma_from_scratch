//! Authentication, per-project authorization, and structured API error types (`T003`).

use std::collections::BTreeMap;
use std::sync::Mutex;

use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use canvas_core::{ClientId, CoreError, ProjectId};
use serde::{Deserialize, Serialize};

use crate::store::StoreError;

/// Maximum permitted WebSocket text frame size (`64 KiB`).
pub const MAX_WS_FRAME_BYTES: usize = 64 * 1024;

/// Maximum permitted HTTP JSON body size (`64 KiB`).
pub const MAX_HTTP_BODY_BYTES: usize = 64 * 1024;

/// Per-project authorization role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Role {
    /// Full access including snapshots and project edits.
    Owner,
    /// Can read and submit document operations.
    Editor,
    /// Read-only access; mutations are rejected.
    Viewer,
}

impl Role {
    /// Returns `true` if this role may mutate project state.
    #[must_use]
    pub const fn can_write(self) -> bool {
        matches!(self, Self::Owner | Self::Editor)
    }
}

/// Server-verified caller identity bound to an auth token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionIdentity {
    /// Authenticated user identifier.
    pub user_id: String,
    /// Authoritative client replica ID assigned by the server (never client-supplied).
    pub client_id: ClientId,
    /// Explicit per-project role map.
    pub project_roles: BTreeMap<ProjectId, Role>,
}

/// Structured error envelope returned by all HTTP and WebSocket boundaries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiErrorBody {
    /// Machine-readable error code.
    pub code: String,
    /// Safe human-readable description (never contains secrets or stack traces).
    pub message: String,
}

/// Structured API error mapped cleanly to HTTP status codes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    /// HTTP status code.
    pub status: StatusCode,
    /// Machine-readable error code.
    pub code: &'static str,
    /// Safe human-readable message.
    pub message: String,
}

impl ApiError {
    /// Creates a `400 Bad Request` error.
    #[must_use]
    pub fn bad_request(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            code,
            message: message.into(),
        }
    }

    /// Creates a `401 Unauthorized` error.
    #[must_use]
    pub fn unauthorized(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            code,
            message: message.into(),
        }
    }

    /// Creates a `403 Forbidden` error.
    #[must_use]
    pub fn forbidden(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::FORBIDDEN,
            code,
            message: message.into(),
        }
    }

    /// Creates a `404 Not Found` error.
    #[must_use]
    pub fn not_found(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            code,
            message: message.into(),
        }
    }

    /// Creates a `409 Conflict` error.
    #[must_use]
    pub fn conflict(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::CONFLICT,
            code,
            message: message.into(),
        }
    }

    /// Creates an error JSON frame suitable for WebSocket error responses.
    #[must_use]
    pub fn to_json_string(&self) -> String {
        let body = ApiErrorWrapper {
            error: ApiErrorBody {
                code: self.code.to_string(),
                message: self.message.clone(),
            },
        };
        serde_json::to_string(&body).unwrap_or_else(|_| {
            r#"{"error":{"code":"internal_error","message":"serialization failed"}}"#.to_string()
        })
    }
}

#[derive(Serialize)]
struct ApiErrorWrapper {
    error: ApiErrorBody,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = self.status;
        let wrapper = ApiErrorWrapper {
            error: ApiErrorBody {
                code: self.code.to_string(),
                message: self.message,
            },
        };
        (status, Json(wrapper)).into_response()
    }
}

impl From<StoreError> for ApiError {
    fn from(err: StoreError) -> Self {
        match err {
            StoreError::ProjectNotFound => {
                Self::not_found("project_not_found", "project not found")
            }
            StoreError::DuplicateProject => {
                Self::conflict("project_already_exists", "project already exists")
            }
            StoreError::Core(CoreError::InvalidProjectId) => {
                Self::bad_request("invalid_project_id", "invalid project id")
            }
            StoreError::Core(core_err) => {
                Self::bad_request("invalid_core_input", core_err.to_string())
            }
            StoreError::Sql(_)
            | StoreError::Json(_)
            | StoreError::CorruptEncoding
            | StoreError::LockPoisoned => Self {
                status: StatusCode::INTERNAL_SERVER_ERROR,
                code: "storage_error",
                message: "storage operation failed".to_string(),
            },
        }
    }
}

/// Thread-safe session token and origin policy registry.
pub struct AuthRegistry {
    tokens: Mutex<BTreeMap<String, SessionIdentity>>,
    allowed_origins: Vec<String>,
}

impl AuthRegistry {
    /// Creates a registry enforcing explicit `allowed_origins`.
    #[must_use]
    pub fn new(allowed_origins: Vec<String>) -> Self {
        Self {
            tokens: Mutex::new(BTreeMap::new()),
            allowed_origins,
        }
    }

    /// Registers a session token with its server-assigned `ClientId` and project roles.
    ///
    /// # Errors
    /// Returns [`ApiError`] if the internal lock is poisoned.
    pub fn register_session(&self, token: &str, identity: SessionIdentity) -> Result<(), ApiError> {
        if token.trim().is_empty() {
            return Err(ApiError::bad_request(
                "invalid_token",
                "token cannot be empty",
            ));
        }
        let mut guard = self.tokens.lock().map_err(|_| ApiError {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            code: "auth_lock_poisoned",
            message: "auth service unavailable".to_string(),
        })?;
        guard.insert(token.to_string(), identity);
        Ok(())
    }

    /// Grants `role` on `project_id` to an existing token (used when a user creates a project).
    ///
    /// # Errors
    /// Returns [`ApiError`] if token is unknown or lock is poisoned.
    pub fn grant_project_role(
        &self,
        token: &str,
        project_id: ProjectId,
        role: Role,
    ) -> Result<(), ApiError> {
        let mut guard = self.tokens.lock().map_err(|_| ApiError {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            code: "auth_lock_poisoned",
            message: "auth service unavailable".to_string(),
        })?;
        let identity = guard
            .get_mut(token)
            .ok_or_else(|| ApiError::unauthorized("invalid_token", "unknown session token"))?;
        identity.project_roles.insert(project_id, role);
        Ok(())
    }

    /// Extracts and verifies the `Authorization: Bearer <token>` header.
    ///
    /// # Errors
    /// Returns `401 Unauthorized` if missing, malformed, or unrecognized.
    pub fn authenticate_headers(
        &self,
        headers: &HeaderMap,
    ) -> Result<(String, SessionIdentity), ApiError> {
        let raw = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| {
                ApiError::unauthorized("missing_auth", "missing authorization header")
            })?;

        let token = raw
            .strip_prefix("Bearer ")
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| {
                ApiError::unauthorized("invalid_auth_scheme", "expected Bearer token")
            })?;

        let guard = self.tokens.lock().map_err(|_| ApiError {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            code: "auth_lock_poisoned",
            message: "auth service unavailable".to_string(),
        })?;
        let identity = guard
            .get(token)
            .cloned()
            .ok_or_else(|| ApiError::unauthorized("invalid_token", "invalid session token"))?;
        Ok((token.to_string(), identity))
    }

    /// Verifies a raw session token from a header or a browser WebSocket query.
    ///
    /// # Errors
    /// Returns `401 Unauthorized` if the token is empty or unrecognized.
    pub fn authenticate_token(&self, token: &str) -> Result<(String, SessionIdentity), ApiError> {
        let token = token.trim();
        if token.is_empty() {
            return Err(ApiError::unauthorized(
                "invalid_token",
                "invalid session token",
            ));
        }
        let guard = self.tokens.lock().map_err(|_| ApiError {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            code: "auth_lock_poisoned",
            message: "auth service unavailable".to_string(),
        })?;
        let identity = guard
            .get(token)
            .cloned()
            .ok_or_else(|| ApiError::unauthorized("invalid_token", "invalid session token"))?;
        Ok((token.to_string(), identity))
    }

    /// Validates the `Origin` header (when provided by a browser) against the explicit allowlist.
    ///
    /// # Errors
    /// Returns `403 Forbidden` if an `Origin` header is present and not explicitly allowlisted.
    pub fn check_origin(&self, headers: &HeaderMap) -> Result<(), ApiError> {
        if let Some(origin_val) = headers.get(header::ORIGIN) {
            let origin = origin_val
                .to_str()
                .map_err(|_| ApiError::forbidden("invalid_origin", "malformed origin header"))?;
            if !self.allowed_origins.iter().any(|allowed| allowed == origin) {
                return Err(ApiError::forbidden(
                    "origin_not_allowed",
                    "origin is not allowlisted",
                ));
            }
        }
        Ok(())
    }

    /// Verifies that `identity` is authorized for `project_id` (and write access if required).
    ///
    /// # Errors
    /// Returns `403 Forbidden` on cross-project access or `Viewer` write attempts.
    pub fn authorize_project(
        &self,
        identity: &SessionIdentity,
        project_id: &ProjectId,
        require_write: bool,
    ) -> Result<Role, ApiError> {
        let role = identity
            .project_roles
            .get(project_id)
            .copied()
            .ok_or_else(|| {
                ApiError::forbidden("cross_project_forbidden", "access denied for project")
            })?;
        if require_write && !role.can_write() {
            return Err(ApiError::forbidden(
                "viewer_read_only",
                "viewer role cannot mutate project",
            ));
        }
        Ok(role)
    }
}
