mod profile;
mod wire;

use anyhow::Result;
use clap::{Args, Parser, Subcommand};
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(about = "Generate the FPGA gate profile or encode a sample stream")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Args)]
struct Inputs {
    /// SBE schema; defaults to schema/order-entry.xml in the repository.
    #[arg(long)]
    schema: Option<PathBuf>,
    /// Risk policy; defaults to policy/default.json in the repository.
    #[arg(long)]
    policy: Option<PathBuf>,
    /// Generated contract directory; defaults to generated/ in the repository.
    #[arg(long)]
    out_dir: Option<PathBuf>,
}

impl Inputs {
    fn paths(self, root: &Path) -> (PathBuf, PathBuf, PathBuf) {
        (
            self.schema
                .unwrap_or_else(|| root.join("schema/order-entry.xml")),
            self.policy
                .unwrap_or_else(|| root.join("policy/default.json")),
            self.out_dir.unwrap_or_else(|| root.join("generated")),
        )
    }
}

#[derive(Subcommand)]
enum Command {
    /// Emit profile constants and the hash manifest.
    Generate {
        #[command(flatten)]
        inputs: Inputs,
        /// Fail on missing or stale output without writing files.
        #[arg(long)]
        check: bool,
    },
    /// Write a signed setup, new order and cancel as binary gate-filter input records.
    Sample {
        #[arg(long)]
        schema: Option<PathBuf>,
        #[arg(long)]
        policy: Option<PathBuf>,
    },
}

fn main() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    match Cli::parse().command {
        Command::Generate { inputs, check } => {
            let (schema, policy, generated) = inputs.paths(root);
            profile::generate(&schema, &policy, &generated, check)?;
            Ok(())
        }
        Command::Sample { schema, policy } => {
            use std::io::{self, Write};
            let profile = profile::load(
                &schema.unwrap_or_else(|| root.join("schema/order-entry.xml")),
                &policy.unwrap_or_else(|| root.join("policy/default.json")),
            )?;
            let wire = wire::Wire::new(&profile);
            let mut output = io::stdout().lock();
            for frame in [
                wire.setup(1),
                wire.order(1, 1, wire.default_order(1)),
                wire.cancel(1, 2, 1),
            ] {
                output.write_all(&(frame.len() as u32).to_be_bytes())?;
                output.write_all(&frame)?;
            }
            Ok(output.flush()?)
        }
    }
}
