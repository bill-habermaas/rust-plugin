//! Example beans and plugins, auto-registered via component scanning.

use std::sync::Arc;

use crate::{Container, Plugin, PluginError, Result};

/// A plain service bean that plugins can have injected.
/// Property: `text.suffix` (default empty).
pub struct TextService {
    suffix: String,
}

impl TextService {
    pub fn new(suffix: impl Into<String>) -> Self {
        Self { suffix: suffix.into() }
    }

    pub fn decorate(&self, s: &str) -> String {
        format!("{s}{}", self.suffix)
    }
}

pub struct Echo;

impl Plugin for Echo {
    fn name(&self) -> &str {
        "echo"
    }
    fn description(&self) -> &str {
        "Print the arguments back"
    }
    fn run(&self, args: &[String]) -> Result<String> {
        Ok(args.join(" "))
    }
}

/// Depends on [`TextService`], injected by the container.
pub struct Upper {
    text: Arc<TextService>,
}

impl Plugin for Upper {
    fn name(&self) -> &str {
        "upper"
    }
    fn description(&self) -> &str {
        "Convert the arguments to upper case"
    }
    fn run(&self, args: &[String]) -> Result<String> {
        if args.is_empty() {
            return Err(PluginError::InvalidArgs("expected some text".into()));
        }
        Ok(self.text.decorate(&args.join(" ").to_uppercase()))
    }
}

pub struct WordCount;

impl Plugin for WordCount {
    fn name(&self) -> &str {
        "wc"
    }
    fn description(&self) -> &str {
        "Count the words in the arguments"
    }
    fn run(&self, args: &[String]) -> Result<String> {
        let n: usize = args.iter().map(|a| a.split_whitespace().count()).sum();
        Ok(n.to_string())
    }
}

fn register(c: &mut Container) {
    c.register(|ctx| Ok(TextService::new(ctx.property_or("text.suffix", ""))));
    c.register_plugin(|_| Ok(Echo));
    c.register_plugin(|ctx| Ok(Upper { text: ctx.get()? }));
    c.register_plugin(|_| Ok(WordCount));
}
crate::component!(register);

#[cfg(test)]
mod tests {
    use super::*;

    fn started(props: &[(&str, &str)]) -> Container {
        let mut c = Container::new();
        c.scan();
        for (k, v) in props {
            c.set_property(*k, *v);
        }
        c.start().unwrap();
        c
    }

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn scan_registers_builtins() {
        let c = started(&[]);
        assert_eq!(c.plugins().len(), 3);
        assert_eq!(c.plugin("echo").unwrap().run(&s(&["a", "b"])).unwrap(), "a b");
        assert_eq!(c.plugin("wc").unwrap().run(&s(&["one two", "three"])).unwrap(), "3");
    }

    #[test]
    fn upper_gets_injected_service_and_property() {
        let c = started(&[("text.suffix", "!")]);
        assert_eq!(c.plugin("upper").unwrap().run(&s(&["hi", "there"])).unwrap(), "HI THERE!");
    }

    #[test]
    fn upper_requires_input() {
        let c = started(&[]);
        assert!(matches!(
            c.plugin("upper").unwrap().run(&[]),
            Err(PluginError::InvalidArgs(_))
        ));
        assert!(c.plugin("nope").is_none());
    }
}
