use std::fmt;

#[derive(Debug)]
pub enum PluginError {
    /// No plugin is registered under this name.
    NotFound(String),
    /// The plugin was called with bad arguments.
    InvalidArgs(String),
    /// The plugin failed while running.
    Failed(String),
    /// The container has no bean definition for this type.
    NoSuchBean(String),
    /// Beans depend on each other in a loop (A -> B -> A).
    Cycle(String),
    /// A dynamic library could not be loaded.
    Load(String),
}

impl fmt::Display for PluginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PluginError::NotFound(n) => write!(f, "plugin '{n}' not found"),
            PluginError::InvalidArgs(m) => write!(f, "invalid arguments: {m}"),
            PluginError::Failed(m) => write!(f, "plugin failed: {m}"),
            PluginError::NoSuchBean(t) => write!(f, "no bean registered for type {t}"),
            PluginError::Cycle(p) => write!(f, "circular dependency: {p}"),
            PluginError::Load(m) => write!(f, "cannot load library: {m}"),
        }
    }
}

impl std::error::Error for PluginError {}

pub type Result<T> = std::result::Result<T, PluginError>;
