//! Núcleo do agent-vision: modelo de domínio, adapters das CLIs de agents,
//! persistência e o gerenciador de ciclo de vida das tarefas.

pub mod adapters;
mod catalog;
pub mod manager;
pub mod model;
pub mod store;

pub use manager::{Manager, ManagerError};
pub use model::*;
pub use store::Store;
