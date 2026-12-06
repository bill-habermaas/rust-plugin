//! `pluginkit`: a [`Plugin`] trait plus a small Spring-style IoC [`Container`].
//!
//! * **Beans** are registered with a factory closure; dependencies are pulled
//!   from the [`Ctx`] passed to it (constructor injection by type).
//! * **Scopes**: singleton (default) or prototype.
//! * **Properties** (`@Value`): `container.set_property(..)` / `ctx.property(..)`.
//! * **Component scan**: [`component!`] self-registers at link time.
//! * **Lifecycle**: [`Plugin::on_start`] / [`Plugin::on_stop`].
//! * **Dynamic loading**: [`Container::load_library`] + [`export_library!`].

pub mod builtin;
mod container;
mod error;

pub use container::{Bean, ComponentRegistration, Container, Ctx, Scope};
pub use error::{PluginError, Result};

/// Re-exported so [`component!`] works in downstream crates.
pub use inventory;

/// A unit of functionality that the CLI can discover and run.
///
/// Plugins are beans: register them with [`Container::register_plugin`].
pub trait Plugin: Send + Sync {
    /// Unique name used to invoke the plugin (e.g. `echo`).
    fn name(&self) -> &str;

    /// One-line description shown by `list`.
    fn description(&self) -> &str;

    /// Execute the plugin with the given arguments and return its output.
    fn run(&self, args: &[String]) -> Result<String>;

    /// Called once by [`Container::start`] after construction (`@PostConstruct`).
    fn on_start(&self) -> Result<()> {
        Ok(())
    }

    /// Called by [`Container::shutdown`] / on drop, in reverse start order (`@PreDestroy`).
    fn on_stop(&self) {}
}

/// Component scanning: self-register a function that adds beans to the container.
///
/// ```ignore
/// fn register(c: &mut pluginkit::Container) { /* c.register(..) */ }
/// pluginkit::component!(register);
/// ```
/// Picked up by [`Container::scan`].
#[macro_export]
macro_rules! component {
    ($f:expr) => {
        $crate::inventory::submit! {
            $crate::ComponentRegistration { register: $f }
        }
    };
}

/// Export the entry point a dynamic plugin library (`cdylib`) must provide.
///
/// ```ignore
/// fn register(c: &mut pluginkit::Container) { /* ... */ }
/// pluginkit::export_library!(register);
/// ```
#[macro_export]
macro_rules! export_library {
    ($f:path) => {
        #[no_mangle]
        pub fn pluginkit_register(c: &mut $crate::Container) {
            $f(c)
        }
    };
}
