use std::path::PathBuf;

use clap::{Parser, Subcommand};
use pluginkit::{Container, PluginError};

#[derive(Parser)]
#[command(name = "plugin-cli", version, about = "A CLI that runs plugins")]
struct Cli {
    /// Dynamic plugin library to load (repeatable). Put before the subcommand.
    #[arg(long = "lib")]
    libs: Vec<PathBuf>,

    /// Set a property, e.g. --set text.suffix=! (repeatable). Put before the subcommand.
    #[arg(long = "set", value_parser = parse_kv)]
    props: Vec<(String, String)>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List available plugins
    List,
    /// Run a plugin by name
    Run {
        /// Plugin name
        plugin: String,
        /// Arguments passed to the plugin
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
}

fn parse_kv(s: &str) -> Result<(String, String), String> {
    s.split_once('=')
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .ok_or_else(|| format!("expected key=value, got '{s}'"))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();

    let mut container = Container::new();
    container.scan(); // component scan: built-ins and any `component!` in this binary

    for (k, v) in cli.props {
        container.set_property(k, v);
    }
    for lib in &cli.libs {
        // SAFETY: the user explicitly asked for this library; it must be built
        // with the same toolchain and pluginkit version as this binary.
        unsafe { container.load_library(lib)? };
    }

    container.start()?; // instantiate + inject + on_start

    match cli.command {
        Command::List => {
            for p in container.plugins() {
                println!("{:<10} {}", p.name(), p.description());
            }
        }
        Command::Run { plugin, args } => {
            let p = container
                .plugin(&plugin)
                .ok_or_else(|| PluginError::NotFound(plugin.clone()))?;
            println!("{}", p.run(&args)?);
        }
    }
    Ok(()) // container drops here -> on_stop for every plugin
}
