//! Example dynamically loaded plugin.
//! Build: `cargo build -p greeter-plugin`, then pass the library to the CLI with `--lib`.

use std::sync::Arc;

use pluginkit::builtin::TextService;
use pluginkit::{export_library, Container, Plugin, Result};

struct Greeter {
    text: Arc<TextService>, // injected from the host's container
    greeting: String,       // from property `greeter.greeting`
}

impl Plugin for Greeter {
    fn name(&self) -> &str {
        "greet"
    }
    fn description(&self) -> &str {
        "Greet someone (loaded dynamically)"
    }
    fn run(&self, args: &[String]) -> Result<String> {
        let who = args.first().map(String::as_str).unwrap_or("world");
        Ok(self.text.decorate(&format!("{}, {who}", self.greeting)))
    }
    fn on_start(&self) -> Result<()> {
        eprintln!("[greeter] started");
        Ok(())
    }
    fn on_stop(&self) {
        eprintln!("[greeter] stopped");
    }
}

fn register(c: &mut Container) {
    c.register_plugin(|ctx| {
        Ok(Greeter {
            text: ctx.get()?,
            greeting: ctx.property_or("greeter.greeting", "Hello"),
        })
    });
}

export_library!(register);
