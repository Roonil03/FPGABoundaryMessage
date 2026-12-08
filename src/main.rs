mod examples;
mod formal;
mod profile;
mod simulation;
mod wire;

use anyhow::Result;
use clap::{Args, Parser, Subcommand};
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(about = "Generate, simulate, or prove the FPGA order-entry gate")]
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
    /// Emit constants, directed examples and the hash manifest.
    Generate {
        #[command(flatten)]
        inputs: Inputs,
        /// Fail on missing or stale output without writing files.
        #[arg(long)]
        check: bool,
    },
    /// Compare reference decisions and delivered bytes against RTL.
    Simulate {
        #[command(flatten)]
        inputs: Inputs,
        #[arg(long, default_value_t = 20261128)]
        seed: u64,
        #[arg(long, default_value_t = 40)]
        groups: u32,
        /// Replay 10,000 seeded frames at three backpressure rates on all datapath widths.
        #[arg(long, conflicts_with = "groups")]
        benchmark: bool,
        /// Source file defining the original byte gate for benchmark comparison.
        #[arg(long, requires = "benchmark")]
        legacy_rtl: Option<PathBuf>,
    },
    /// Prove the gate's safety assertions by temporal induction.
    Prove,
    /// Write a signed setup, new order and cancel as binary gate-filter input records.
    Sample {
        #[arg(long)]
        schema: Option<PathBuf>,
        #[arg(long)]
        policy: Option<PathBuf>,
    },
    /// Seek a bounded witness for each formal cover point.
    Cover {
        #[arg(long, default_value = "128", value_parser = clap::value_parser!(u32).range(1..))]
        depth: u32,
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
        Command::Simulate {
            inputs,
            seed,
            groups,
            benchmark,
            legacy_rtl,
        } => {
            let (schema, policy, generated) = inputs.paths(root);
            let profile = profile::generate(&schema, &policy, &generated, true)?;
            let mode = if benchmark {
                simulation::Mode::Benchmark { legacy_rtl }
            } else {
                simulation::Mode::Legacy { groups }
            };
            simulation::run(root, &generated, &profile, seed, mode)
        }
        Command::Prove => formal::prove(root),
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
        Command::Cover { depth } => formal::cover(root, depth),
    }
}
