use anyhow::{ensure, Context, Result};
use std::{path::Path, process::Command};

const PREPARE: &str = "read_verilog -formal -sv -Igenerated -Iformal rtl/boundary_gate.sv formal/boundary_gate_formal.sv;
    prep -top boundary_gate_formal; async2sync; flatten; memory_map; opt; chformal -cover -remove";

fn yosys(root: &Path, script: &str) -> Result<()> {
    let status = Command::new("yosys")
        .args(["-Q", "-q", "-p", script])
        .current_dir(root)
        .status()
        .context("starting Yosys")?;
    ensure!(status.success(), "Yosys exited with {status}");
    Ok(())
}

pub fn prove(root: &Path) -> Result<()> {
    yosys(
        root,
        &format!(
            "{PREPARE}; sat -verify -set-assumes -prove-asserts -seq 3 -tempinduct -maxsteps 8"
        ),
    )?;
    println!("Boundary gate assertions passed by temporal induction.");
    Ok(())
}

pub fn cover(root: &Path, depth: u32) -> Result<()> {
    let mut script = format!("{PREPARE}; chformal -assert -remove; opt_clean");
    // A counterexample to "always zero" is a witness for that cover point.
    for point in [
        "cover_new",
        "cover_cancel",
        "cover_stall_resume",
        "cover_stall_kill",
    ] {
        script.push_str(&format!(
            "; sat -set-assumes -seq {depth} -falsify -prove dut.{point} 0"
        ));
    }
    yosys(root, &script)?;
    println!("All four cover points have witnesses within {depth} cycles.");
    Ok(())
}
