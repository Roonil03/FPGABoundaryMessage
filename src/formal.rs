use anyhow::{ensure, Context, Result};
use std::{path::Path, process::Command};

const INPUT_WIDTHS: [u32; 3] = [8, 32, 64];

fn prepare(width: u32) -> String {
    format!(
        "read_verilog -formal -sv -Igenerated -Iformal rtl/boundary_gate.sv formal/boundary_gate_formal.sv;
        chparam -set DATA_WIDTH {width} boundary_gate_formal;
        prep -top boundary_gate_formal; async2sync; flatten; memory_map; opt; chformal -cover -remove"
    )
}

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
    for width in INPUT_WIDTHS {
        yosys(
            root,
            &format!(
                "{}; sat -verify -set-assumes -prove-asserts -seq 3 -tempinduct -maxsteps 8",
                prepare(width)
            ),
        )
        .with_context(|| format!("proving {width}-bit ingress"))?;
        println!("{width}-bit ingress assertions passed by temporal induction.");
    }
    Ok(())
}

pub fn cover(root: &Path, depth: u32) -> Result<()> {
    for width in INPUT_WIDTHS {
        let mut script = format!("{}; chformal -assert -remove; opt_clean", prepare(width));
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
        yosys(root, &script).with_context(|| format!("covering {width}-bit ingress"))?;
        println!("All four {width}-bit ingress cover points have witnesses within {depth} cycles.");
    }
    Ok(())
}
