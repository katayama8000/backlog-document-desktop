//! Minimal Backlog API client covering what backlog-document-desktop needs.

mod client;
mod error;
pub mod oauth;
mod space_url;
mod types;

pub use client::{Auth, Client, FileContent, OAuthSession, Retired};
#[cfg(feature = "test-util")]
pub use error::refused_connection;
pub use error::{ApiErrorItem, Error};
pub use space_url::SpaceUrl;
pub use types::{
    ContentUpdate, ContentUpdateCode, Document, DocumentTree, Project, TreeNode, User,
};
