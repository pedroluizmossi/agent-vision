//! Núcleo do agent-vision: modelo de domínio, adapters das CLIs de agents,
//! persistência e o gerenciador de ciclo de vida das tarefas.

pub mod adapters;
pub mod benchmarks;
pub mod bundle;
mod cache;
mod catalog;
pub mod cli_config;
pub mod cli_hooks;
pub mod cli_link;
pub mod cli_skill;
pub mod comms;
pub mod connections;
pub mod continuous;
#[cfg(test)]
mod core_ts;
pub mod cost;
pub mod docbot;
pub mod estimate;
pub mod export;
pub mod forecast;
pub mod health;
pub mod formats;
pub mod git;
mod html_markdown;
pub mod images;
pub mod integrations;
pub mod jobs;
pub mod journal;
pub mod manager;
pub mod model;
pub mod nofollow;
pub mod orchestration;
pub mod paths;
pub mod process;
pub mod schedules;
pub mod service_assist;
pub mod service_profiles;
pub mod assistant;
pub mod service_vars;
pub mod task_pull;
pub mod shell;
pub mod session_stats;
pub mod secret;
pub mod sessions;
pub mod skills;
pub mod statusline;
pub mod presets;
pub mod store;
pub mod template_vars;
pub mod work;
pub mod work_watch;

pub use git::{FileChange, FileDiff, GitCommit, GitInfo, TaskReview};
pub use manager::{BOT_RUNS_PER_HOUR, Delegation, Health, Limits, Manager, ManagerError, MessageOptions, PermissionAnswer, PreparedAnalysis, ProjectRepoStatus, RESUME_MESSAGE, RefreshOutcome, SubmitOptions, TaskServices, TerminalTurn};
pub use model::*;
pub use store::Store;
