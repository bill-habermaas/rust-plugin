# rust-plugin-cli

Cargo workspace:

- `crates/pluginkit` (lib): `Plugin` trait, Spring-style IoC `Container`, built-in plugins
- `crates/cli` (bin `plugin-cli`): CLI that scans, loads, starts and runs plugins
- `plugins/greeter` (cdylib): example plugin loaded at runtime

```
cargo build
cargo run -p plugin-cli -- list
cargo run -p plugin-cli -- --set text.suffix=! run upper hello world
# dynamic plugin (.so on Linux, .dylib on macOS, greeter.dll on Windows)
cargo run -p plugin-cli -- --lib target/debug/libgreeter.so --set greeter.greeting=Hi run greet Ada
cargo test
```
Global flags (`--lib`, `--set`) go before the subcommand.

## Spring concept -> pluginkit

| Spring | pluginkit |
|---|---|
| `@Component` + classpath scan | `component!(register_fn)` + `container.scan()` |
| `@Bean` method | `container.register(\|ctx\| Ok(MyBean::new(..)))` |
| `@Autowired` / constructor injection | `ctx.get::<Dep>()?` inside the factory |
| `@Scope("prototype")` | `register_prototype` |
| `@Value("${key}")` | `ctx.property("key")`, `container.set_property` |
| `@PostConstruct` / `@PreDestroy` | `Plugin::on_start` / `Plugin::on_stop` |
| `ApplicationContext.refresh()` / `close()` | `container.start()` / `shutdown()` (also on drop) |
| Circular dependency error | `PluginError::Cycle("A -> B -> A")` |

Inject an interface by registering `Arc<dyn MyTrait>` as the bean type
(`c.register::<Arc<dyn MyTrait>, _>(|_| Ok(Arc::new(Impl)))`; the trait needs `Send + Sync`).

## Writing a dynamic plugin

New `cdylib` crate depending on `pluginkit`:

```rust
use pluginkit::{export_library, Container, Plugin, Result};

struct Hello;
impl Plugin for Hello {
    fn name(&self) -> &str { "hello" }
    fn description(&self) -> &str { "Say hello" }
    fn run(&self, _: &[String]) -> Result<String> { Ok("Hello!".into()) }
}

fn register(c: &mut Container) { c.register_plugin(|_| Ok(Hello)); }
export_library!(register);
```

**Caveat:** Rust has no stable ABI. Build plugins with the same compiler and the
same `pluginkit` source as the host (this workspace does). Only load libraries you trust.
