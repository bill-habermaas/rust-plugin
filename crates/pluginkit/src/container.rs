use std::any::{type_name, Any, TypeId};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use crate::{Plugin, PluginError, Result};

/// A type-erased bean instance.
pub type Bean = Arc<dyn Any + Send + Sync>;
type Factory = Arc<dyn Fn(&Ctx<'_>) -> Result<Bean> + Send + Sync>;
type Upcast = Arc<dyn Fn(Bean) -> Arc<dyn Plugin> + Send + Sync>;

/// Bean lifetime.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    /// One shared instance (default).
    Singleton,
    /// A new instance on every lookup.
    Prototype,
}

struct Definition {
    type_name: &'static str,
    scope: Scope,
    factory: Factory,
}

struct PluginEntry {
    id: TypeId,
    name: &'static str,
    upcast: Upcast,
}

/// Registered by [`crate::component!`], executed by [`Container::scan`].
pub struct ComponentRegistration {
    pub register: fn(&mut Container),
}
inventory::collect!(ComponentRegistration);

/// Resolution context handed to bean factories. Use it to inject dependencies.
pub struct Ctx<'a> {
    container: &'a Container,
    chain: RefCell<Vec<(TypeId, &'static str)>>,
}

impl<'a> Ctx<'a> {
    fn new(container: &'a Container) -> Self {
        Self { container, chain: RefCell::new(Vec::new()) }
    }

    /// Inject a dependency by type.
    pub fn get<T: Any + Send + Sync>(&self) -> Result<Arc<T>> {
        self.container.resolve::<T>(self)
    }

    /// Read a property (`@Value`).
    pub fn property(&self, key: &str) -> Option<&str> {
        self.container.property(key)
    }

    pub fn property_or(&self, key: &str, default: &str) -> String {
        self.property(key).unwrap_or(default).to_string()
    }
}

/// The IoC container. Fields drop in declaration order, so `libraries`
/// is last: loaded code must outlive every object whose vtable lives in it.
#[derive(Default)]
pub struct Container {
    definitions: HashMap<TypeId, Definition>,
    singletons: Mutex<HashMap<TypeId, Bean>>,
    plugin_entries: Vec<PluginEntry>,
    properties: HashMap<String, String>,
    started: Vec<Arc<dyn Plugin>>,
    libraries: Vec<libloading::Library>,
}

impl Container {
    pub fn new() -> Self {
        Self::default()
    }

    // ---------- registration ----------

    /// Register a singleton bean of type `T`.
    pub fn register<T, F>(&mut self, factory: F) -> &mut Self
    where
        T: Any + Send + Sync,
        F: Fn(&Ctx<'_>) -> Result<T> + Send + Sync + 'static,
    {
        self.define::<T, F>(Scope::Singleton, factory)
    }

    /// Register a bean that is rebuilt on every lookup.
    pub fn register_prototype<T, F>(&mut self, factory: F) -> &mut Self
    where
        T: Any + Send + Sync,
        F: Fn(&Ctx<'_>) -> Result<T> + Send + Sync + 'static,
    {
        self.define::<T, F>(Scope::Prototype, factory)
    }

    /// Register a plugin bean. It is instantiated and started by [`Container::start`].
    pub fn register_plugin<P, F>(&mut self, factory: F) -> &mut Self
    where
        P: Plugin + 'static,
        F: Fn(&Ctx<'_>) -> Result<P> + Send + Sync + 'static,
    {
        self.define::<P, F>(Scope::Singleton, factory);
        let upcast: Upcast = Arc::new(|bean: Bean| -> Arc<dyn Plugin> {
            bean.downcast::<P>()
                .unwrap_or_else(|_| panic!("bean type mismatch"))
        });
        let id = TypeId::of::<P>();
        self.plugin_entries.retain(|e| e.id != id);
        self.plugin_entries.push(PluginEntry { id, name: type_name::<P>(), upcast });
        self
    }

    fn define<T, F>(&mut self, scope: Scope, factory: F) -> &mut Self
    where
        T: Any + Send + Sync,
        F: Fn(&Ctx<'_>) -> Result<T> + Send + Sync + 'static,
    {
        let factory: Factory = Arc::new(move |ctx: &Ctx<'_>| -> Result<Bean> {
            factory(ctx).map(|v| Arc::new(v) as Bean)
        });
        let id = TypeId::of::<T>();
        self.definitions
            .insert(id, Definition { type_name: type_name::<T>(), scope, factory });
        self.singletons.lock().unwrap().remove(&id);
        self
    }

    /// Component scan: run every function registered with [`crate::component!`].
    pub fn scan(&mut self) -> &mut Self {
        for c in inventory::iter::<ComponentRegistration> {
            (c.register)(self);
        }
        self
    }

    // ---------- properties ----------

    pub fn set_property(&mut self, key: impl Into<String>, value: impl Into<String>) -> &mut Self {
        self.properties.insert(key.into(), value.into());
        self
    }

    pub fn property(&self, key: &str) -> Option<&str> {
        self.properties.get(key).map(String::as_str)
    }

    // ---------- lookup ----------

    /// Get a bean by type.
    pub fn get<T: Any + Send + Sync>(&self) -> Result<Arc<T>> {
        Ctx::new(self).get::<T>()
    }

    fn resolve<T: Any + Send + Sync>(&self, ctx: &Ctx<'_>) -> Result<Arc<T>> {
        let bean = self.resolve_id(TypeId::of::<T>(), type_name::<T>(), ctx)?;
        bean.downcast::<T>()
            .map_err(|_| PluginError::Failed(format!("bean type mismatch for {}", type_name::<T>())))
    }

    fn resolve_id(&self, id: TypeId, name: &'static str, ctx: &Ctx<'_>) -> Result<Bean> {
        let def = self
            .definitions
            .get(&id)
            .ok_or_else(|| PluginError::NoSuchBean(name.to_string()))?;

        if def.scope == Scope::Singleton {
            let cached = self.singletons.lock().unwrap().get(&id).cloned();
            if let Some(b) = cached {
                return Ok(b);
            }
        }

        {
            let mut chain = ctx.chain.borrow_mut();
            if chain.iter().any(|(i, _)| *i == id) {
                let mut path: Vec<&str> = chain.iter().map(|(_, n)| *n).collect();
                path.push(def.type_name);
                return Err(PluginError::Cycle(path.join(" -> ")));
            }
            chain.push((id, def.type_name));
        }
        let built = (def.factory)(ctx); // no locks / borrows held here
        ctx.chain.borrow_mut().pop();
        let bean = built?;

        Ok(match def.scope {
            // If another thread won the race, keep its instance.
            Scope::Singleton => self
                .singletons
                .lock()
                .unwrap()
                .entry(id)
                .or_insert(bean)
                .clone(),
            Scope::Prototype => bean,
        })
    }

    // ---------- lifecycle ----------

    /// Instantiate all plugin beans (eagerly, like Spring singletons) and call `on_start`.
    pub fn start(&mut self) -> Result<()> {
        if !self.started.is_empty() {
            return Ok(());
        }
        let mut started: Vec<Arc<dyn Plugin>> = Vec::new();
        let result = self.start_all(&mut started);
        if let Err(e) = result {
            for p in started.iter().rev() {
                p.on_stop();
            }
            return Err(e);
        }
        self.started = started;
        Ok(())
    }

    fn start_all(&self, started: &mut Vec<Arc<dyn Plugin>>) -> Result<()> {
        let ctx = Ctx::new(self);
        for e in &self.plugin_entries {
            let bean = self.resolve_id(e.id, e.name, &ctx)?;
            let plugin = (e.upcast)(bean);
            if started.iter().any(|p| p.name() == plugin.name()) {
                return Err(PluginError::Failed(format!(
                    "duplicate plugin name '{}'",
                    plugin.name()
                )));
            }
            plugin.on_start()?;
            started.push(plugin);
        }
        Ok(())
    }

    /// Call `on_stop` on started plugins in reverse order. Also runs on drop.
    pub fn shutdown(&mut self) {
        for p in self.started.drain(..).rev() {
            p.on_stop();
        }
    }

    /// Started plugins, in registration order.
    pub fn plugins(&self) -> &[Arc<dyn Plugin>] {
        &self.started
    }

    pub fn plugin(&self, name: &str) -> Option<Arc<dyn Plugin>> {
        self.started.iter().find(|p| p.name() == name).cloned()
    }

    // ---------- dynamic loading ----------

    /// Load a plugin library and let it register its beans.
    ///
    /// Call before [`Container::start`]. The library stays loaded for the
    /// lifetime of the container.
    ///
    /// # Safety
    /// Rust has no stable ABI: the library must be built with the **same
    /// compiler and the same `pluginkit` source** as the host (e.g. from this
    /// workspace), and must come from a source you trust.
    pub unsafe fn load_library(&mut self, path: impl AsRef<Path>) -> Result<()> {
        let lib = libloading::Library::new(path.as_ref())
            .map_err(|e| PluginError::Load(e.to_string()))?;
        {
            let register: libloading::Symbol<fn(&mut Container)> = lib
                .get(b"pluginkit_register\0")
                .map_err(|e| PluginError::Load(e.to_string()))?;
            register(self);
        }
        self.libraries.push(lib);
        Ok(())
    }
}

impl Drop for Container {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Repo;
    struct Service {
        _repo: Arc<Repo>,
    }

    #[test]
    fn injects_dependencies_as_singletons() {
        let mut c = Container::new();
        c.register(|_| Ok(Repo));
        c.register(|ctx| Ok(Service { _repo: ctx.get()? }));
        let a = c.get::<Service>().unwrap();
        let b = c.get::<Service>().unwrap();
        assert!(Arc::ptr_eq(&a, &b));
    }

    #[test]
    fn prototype_builds_new_instances() {
        let mut c = Container::new();
        c.register_prototype(|_| Ok(Repo));
        assert!(!Arc::ptr_eq(&c.get::<Repo>().unwrap(), &c.get::<Repo>().unwrap()));
    }

    #[test]
    fn missing_bean_is_an_error() {
        let c = Container::new();
        assert!(matches!(c.get::<Repo>(), Err(PluginError::NoSuchBean(_))));
    }

    struct A {
        _b: Arc<B>,
    }
    struct B {
        _a: Arc<A>,
    }

    #[test]
    fn detects_cycles() {
        let mut c = Container::new();
        c.register(|ctx| Ok(A { _b: ctx.get()? }));
        c.register(|ctx| Ok(B { _a: ctx.get()? }));
        assert!(matches!(c.get::<A>(), Err(PluginError::Cycle(_))));
    }

    struct Probe(Arc<AtomicUsize>);
    impl Plugin for Probe {
        fn name(&self) -> &str {
            "probe"
        }
        fn description(&self) -> &str {
            "lifecycle probe"
        }
        fn run(&self, _: &[String]) -> Result<String> {
            Ok(String::new())
        }
        fn on_start(&self) -> Result<()> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
        fn on_stop(&self) {
            self.0.fetch_sub(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn plugin_lifecycle() {
        let n = Arc::new(AtomicUsize::new(0));
        let mut c = Container::new();
        let n2 = n.clone();
        c.register_plugin(move |_| Ok(Probe(n2.clone())));
        c.start().unwrap();
        assert_eq!(n.load(Ordering::SeqCst), 1);
        assert!(c.plugin("probe").is_some());
        c.shutdown();
        assert_eq!(n.load(Ordering::SeqCst), 0);
    }
}
