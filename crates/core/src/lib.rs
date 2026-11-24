//! Núcleo do agent-vision: modelo de domínio, adapters das CLIs de agents,
//! persistência e o gerenciador de ciclo de vida das tarefas.

pub mod adapters;
mod cache;
mod catalog;
pub mod git;
pub mod manager;
pub mod model;
pub mod store;

pub use git::{FileChange, FileDiff, GitCommit, GitInfo, TaskReview};
pub use manager::{Manager, ManagerError};
pub use model::*;
pub use store::Store;
