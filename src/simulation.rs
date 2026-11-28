use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{bail, ensure, Context, Result};
use rand::{rngs::StdRng, seq::SliceRandom, Rng, RngCore, SeedableRng};
use serde::Deserialize;

use crate::profile::{Profile, REASONS};
use crate::wire::{Order, Wire};

#[derive(Clone, Copy)]
enum Control {
    Reset = 0,
    Kill = 1,
    WindowTick = 2,
}

impl Control {
    fn command(self) -> &'static str {
        match self {
            Self::Reset => "RESET",
            Self::Kill => "KILL",
            Self::WindowTick => "WINDOW",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Interruption {
    #[default]
    None = 0,
    Kill = 1,
    Reset = 2,
    MissingLast = 3,
}

impl Interruption {
    fn control(self) -> Option<Control> {
        match self {
            Self::None => None,
            Self::Kill => Some(Control::Kill),
            Self::Reset | Self::MissingLast => Some(Control::Reset),
        }
    }
}

#[derive(Default)]
struct Frame {
    bytes: Vec<u8>,
    stall_cycles: u8,
    bubbles: bool,
    interruption: Interruption,
    reason: Option<u8>,
    forwarded: Option<bool>,
}

enum Operation {
    Control(Control),
    Frame(Frame),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum StateValue {
    Flag(bool),
    Counter(u32),
}

impl StateValue {
    fn number(&self) -> u32 {
        match self {
            Self::Flag(value) => u32::from(*value),
            Self::Counter(value) => *value,
        }
    }
}

struct Event {
    name: String,
    operation: Operation,
    state: BTreeMap<String, StateValue>,
}

impl Event {
    fn frame(name: &str, bytes: Vec<u8>) -> Self {
        Self::new(
            name,
            Operation::Frame(Frame {
                bytes,
                ..Frame::default()
            }),
        )
    }

    fn control(name: &str, control: Control) -> Self {
        Self::new(name, Operation::Control(control))
    }

    fn new(name: &str, operation: Operation) -> Self {
        Self {
            name: name.to_owned(),
            operation,
            state: BTreeMap::new(),
        }
    }

    fn has_rtl_row(&self) -> bool {
        // An empty datagram cannot produce a byte-stream transfer.
        !matches!(&self.operation, Operation::Frame(frame) if frame.bytes.is_empty())
    }
}

#[derive(Deserialize)]
struct Examples {
    cases: Vec<ExampleCase>,
}

#[derive(Deserialize)]
struct ExampleCase {
    name: String,
    steps: Vec<ExampleStep>,
}

#[derive(Deserialize)]
struct ExampleStep {
    #[serde(flatten)]
    operation: ExampleOperation,
    #[serde(default)]
    expect_state: BTreeMap<String, StateValue>,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum ExampleOperation {
    Frame {
        hex: String,
        reason: String,
        forwarded: bool,
        #[serde(default)]
        stall_cycles: u8,
    },
    Reset,
    Kill,
    WindowTick,
}

fn reason_code(reason: &str) -> Result<u8> {
    let index = REASONS
        .iter()
        .position(|name| *name == reason)
        .with_context(|| format!("unknown example decision reason {reason}"))?;
    Ok(u8::try_from(index)?)
}

fn read_examples(path: &Path) -> Result<Vec<Event>> {
    let content = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let examples: Examples =
        serde_json::from_slice(&content).with_context(|| format!("parsing {}", path.display()))?;
    let mut events = Vec::new();
    for case in examples.cases {
        events.push(Event::control(&case.name, Control::Reset));
        for step in case.steps {
            let operation = match step.operation {
                ExampleOperation::Frame {
                    hex,
                    reason,
                    forwarded,
                    stall_cycles,
                } => Operation::Frame(Frame {
                    bytes: hex::decode(hex)
                        .with_context(|| format!("decoding {} frame", case.name))?,
                    reason: Some(reason_code(&reason)?),
                    forwarded: Some(forwarded),
                    stall_cycles,
                    ..Frame::default()
                }),
                ExampleOperation::Reset => Operation::Control(Control::Reset),
                ExampleOperation::Kill => Operation::Control(Control::Kill),
                ExampleOperation::WindowTick => Operation::Control(Control::WindowTick),
            };
            events.push(Event {
                name: case.name.clone(),
                operation,
                state: step.expect_state,
            });
        }
    }
    Ok(events)
}

fn benchmark_count(profile: &Profile) -> usize {
    let policy = &profile.policy;
    // Quantity one at the minimum price is admissible iff any new order is.
    if policy.min_price > policy.max_notional {
        return 0;
    }
    usize::from(
        policy
            .order_id_capacity
            .min(policy.max_orders_per_window)
            .min(3),
    )
}

fn append_random_sessions(events: &mut Vec<Event>, profile: &Profile, seed: u64, groups: u32) {
    let wire = Wire::new(profile);
    let mut rng = StdRng::seed_from_u64(seed);
    let policy = &profile.policy;
    // The policy supports only positive instrument IDs.
    let denied_instrument = 0;
    let quantities = [
        0,
        1,
        policy.max_quantity,
        policy.max_quantity.saturating_add(1),
    ];
    let prices = [
        0,
        policy.min_price,
        policy.max_price,
        policy.max_price.saturating_add(1),
        1 << 63,
    ];

    for group in 0..groups {
        let name = format!("random-{seed}-{group}");
        let epoch = group + 1;
        events.push(Event::control(&name, Control::Reset));
        events.push(Event::frame(&name, wire.setup(epoch)));
        for sequence in 1..=25 {
            let order = Order {
                order_id: rng.gen_range(1..12),
                instrument: *[
                    *policy
                        .allowed_instruments
                        .choose(&mut rng)
                        .expect("validated instrument list"),
                    denied_instrument,
                ]
                .choose(&mut rng)
                .unwrap(),
                side: *[1, 2, 1, 3].choose(&mut rng).unwrap(),
                quantity: *quantities.choose(&mut rng).unwrap(),
                price: *prices.choose(&mut rng).unwrap(),
            };
            let order_id = order.order_id;
            let packet = wire.order(epoch, sequence, order);
            if rng.gen_ratio(1, 4) {
                // Exercise structural errors without consuming the valid sequence.
                let mut mutated = packet.clone();
                let index = *[0, 4, 6, 8, 10, 12].choose(&mut rng).unwrap();
                mutated[index] ^= rng.gen_range(1..=u8::MAX);
                events.push(Event::frame(&name, mutated));
            }

            let bytes = match rng.gen_range(0..7) {
                0 => wire.heartbeat(epoch, sequence),
                1 => wire.cancel(epoch, sequence, order_id),
                2 => wire.order(epoch, sequence, wire.default_order(sequence)),
                _ => packet,
            };
            if rng.gen_ratio(1, 6) {
                events.push(Event::control(&name, Control::WindowTick));
            }
            let frame = Frame {
                bytes: bytes.clone(),
                stall_cycles: rng.gen_range(0..6),
                bubbles: sequence % 2 == 1,
                ..Frame::default()
            };
            events.push(Event::new(&name, Operation::Frame(frame)));
            if rng.gen_ratio(1, 8) {
                events.push(Event::frame(&name, bytes));
            }
        }
        let mut malformed = vec![0; rng.gen_range(1..150)];
        rng.fill_bytes(&mut malformed);
        events.push(Event::frame(&name, malformed));
    }
}

fn append_probes(events: &mut Vec<Event>, profile: &Profile) -> Result<()> {
    let wire = Wire::new(profile);
    let count = benchmark_count(profile);
    let interruptions = [
        Interruption::Kill,
        Interruption::Reset,
        Interruption::MissingLast,
    ];
    for interruption in interruptions {
        if count == 0 && interruption != Interruption::MissingLast {
            continue;
        }
        let name = format!("atomic-{}", interruption as u8);
        events.push(Event::control(&name, Control::Reset));
        events.push(Event::frame(&name, wire.setup(1)));
        let frame = Frame {
            bytes: wire.order(1, 1, wire.default_order(5)),
            interruption,
            stall_cycles: 8,
            ..Frame::default()
        };
        events.push(Event::new(&name, Operation::Frame(frame)));
        events.push(Event::frame(&name, wire.order(1, 2, wire.default_order(6))));
    }
    if count != 0 {
        events.push(Event::control("latency", Control::Reset));
        events.push(Event::frame("latency", wire.setup(1)));
        let ok = reason_code("OK")?;
        for sequence in 1..=count as u32 {
            let frame = Frame {
                bytes: wire.order(1, sequence, wire.default_order(sequence)),
                reason: Some(ok),
                forwarded: Some(true),
                ..Frame::default()
            };
            events.push(Event::new("latency", Operation::Frame(frame)));
        }
    }
    Ok(())
}

struct TraceLayout {
    model_rows: usize,
    rtl_rows: usize,
    model_indexes: Vec<usize>,
}

fn write_inputs(
    events: &[Event],
    wire: &Wire<'_>,
    mut commands: impl Write,
    mut trace: impl Write,
) -> Result<TraceLayout> {
    let mut layout = TraceLayout {
        model_rows: 0,
        rtl_rows: 0,
        model_indexes: Vec::with_capacity(events.len()),
    };
    for event in events {
        match &event.operation {
            Operation::Control(control) => {
                writeln!(commands, "{}", control.command())?;
                layout.model_rows += 1;
                writeln!(trace, "{}", *control as u8)?;
            }
            Operation::Frame(frame) => {
                if frame.interruption != Interruption::MissingLast {
                    let hex = if frame.bytes.is_empty() {
                        "-".to_owned()
                    } else {
                        hex::encode(&frame.bytes)
                    };
                    writeln!(commands, "FRAME {hex}")?;
                    layout.model_rows += 1;
                }
                if let Some(control) = frame.interruption.control() {
                    writeln!(commands, "{}", control.command())?;
                    layout.model_rows += 1;
                }
                if event.has_rtl_row() {
                    write!(
                        trace,
                        "3 {} {} {} {} {}",
                        frame.bytes.len(),
                        u8::from(wire.authentication(&frame.bytes)),
                        frame.stall_cycles,
                        u8::from(frame.bubbles),
                        frame.interruption as u8
                    )?;
                    for byte in &frame.bytes {
                        write!(trace, " {byte:02x}")?;
                    }
                    writeln!(trace)?;
                }
            }
        }
        layout.rtl_rows += usize::from(event.has_rtl_row());
        layout.model_indexes.push(layout.model_rows - 1);
    }
    commands.flush()?;
    trace.flush()?;
    Ok(layout)
}

const STATE_FIELDS: [&str; 6] = [
    "armed",
    "killed",
    "epoch",
    "expected",
    "used_ids",
    "rate_count",
];

#[derive(Debug, PartialEq, Eq)]
struct Decision<'a> {
    reason: u8,
    state: [u32; STATE_FIELDS.len()],
    delivered: &'a str,
}

impl<'a> Decision<'a> {
    fn parse(fields: &[&'a str]) -> Result<Self> {
        ensure!(
            fields.len() == 8,
            "expected 8 decision fields, saw {}",
            fields.len()
        );
        let reason = fields[0].parse().context("invalid decision reason")?;
        let mut state = [0; STATE_FIELDS.len()];
        for ((observed, field), value) in fields[1..7].iter().zip(STATE_FIELDS).zip(&mut state) {
            *value = observed
                .parse()
                .with_context(|| format!("invalid state field {field}"))?;
        }
        Ok(Self {
            reason,
            state,
            delivered: fields[7],
        })
    }

    fn check_expected_state(&self, state: &BTreeMap<String, StateValue>) -> Result<()> {
        for (name, expected) in state {
            let index = STATE_FIELDS
                .iter()
                .position(|&field| field == name.as_str())
                .with_context(|| format!("unknown expected state field {name}"))?;
            let actual = self.state[index];
            let expected = expected.number();
            ensure!(
                actual == expected,
                "{name} is {actual}, expected {expected}"
            );
        }
        Ok(())
    }
}

#[derive(Default)]
struct Measurements {
    frames: usize,
    delivered: usize,
    timings: Vec<(i64, i64)>,
}

fn compare(
    events: &[Event],
    layout: &TraceLayout,
    reference: &str,
    rtl: &str,
) -> Result<Measurements> {
    let reference: Vec<_> = reference.lines().collect();
    let rows: Vec<_> = rtl
        .lines()
        .filter_map(|line| line.strip_prefix("ROW "))
        .collect();
    ensure!(
        reference.len() == layout.model_rows,
        "expected {} reference decisions, saw {}",
        layout.model_rows,
        reference.len()
    );
    ensure!(
        rows.len() == layout.rtl_rows,
        "expected {} RTL rows, saw {}",
        layout.rtl_rows,
        rows.len()
    );

    let mut rows = rows.into_iter();
    let mut measurements = Measurements::default();
    for (event, &index) in events.iter().zip(&layout.model_indexes) {
        let operation = match event.operation {
            Operation::Control(control) => control.command(),
            Operation::Frame(_) => "FRAME",
        };
        let label = format!("{}, command {} ({operation})", event.name, index + 1);
        let mut compare_event = || -> Result<()> {
            let fields: Vec<_> = reference[index].split_whitespace().collect();
            let mut expected = Decision::parse(&fields).context("reading reference decision")?;
            expected.check_expected_state(&event.state)?;
            if let Operation::Frame(frame) = &event.operation {
                if matches!(frame.interruption, Interruption::Kill | Interruption::Reset) {
                    // The RTL reports the decision before revocation, then exposes the
                    // state and output after the kill or reset.
                    let prior: Vec<_> = reference[index - 1].split_whitespace().collect();
                    let prior =
                        Decision::parse(&prior).context("reading revoked reference decision")?;
                    ensure!(
                        prior.delivered == hex::encode(&frame.bytes),
                        "revocation probe requires an admitted order"
                    );
                    expected.reason = prior.reason;
                }
                if let Some(reason) = frame.reason {
                    ensure!(
                        expected.reason == reason,
                        "reference reason {}, expected {reason}",
                        expected.reason
                    );
                }
                if let Some(forwarded) = frame.forwarded {
                    let delivered = if forwarded {
                        hex::encode(&frame.bytes)
                    } else {
                        "-".to_owned()
                    };
                    ensure!(
                        expected.delivered == delivered,
                        "unexpected reference output {}",
                        expected.delivered
                    );
                }
            }
            if !event.has_rtl_row() {
                return Ok(());
            }

            let row = rows.next().context("missing RTL row")?;
            let fields: Vec<_> = row.split_whitespace().collect();
            ensure!(
                fields.len() == 10,
                "expected 10 RTL fields, saw {}",
                fields.len()
            );
            let actual = Decision::parse(&fields[..8]).context("reading RTL decision")?;
            ensure!(
                actual == expected,
                "\nreference {expected:?}\nRTL       {actual:?}"
            );
            measurements.frames += usize::from(matches!(event.operation, Operation::Frame(_)));
            if actual.delivered != "-" {
                measurements.delivered += 1;
                if event.name == "latency" {
                    let start = fields[8]
                        .parse()
                        .context("invalid first input handshake cycle")?;
                    let end = fields[9]
                        .parse()
                        .context("invalid output handshake cycle")?;
                    ensure!(
                        start >= 0 && end >= start,
                        "invalid handshake timing {start} to {end}"
                    );
                    measurements.timings.push((start, end));
                }
            }
            Ok(())
        };
        compare_event().context(label)?;
    }
    Ok(measurements)
}

fn print_measurements(measurements: Measurements, events: usize, profile: &Profile) -> Result<()> {
    let Measurements {
        frames,
        delivered,
        timings,
    } = measurements;
    ensure!(
        timings.len() == benchmark_count(profile),
        "missing benchmark transfers"
    );
    println!("PASS: {events} stream events, {frames} frames, {delivered} packets delivered.");
    if timings.is_empty() {
        println!(
            "Admission-dependent revocation and timing probes skipped: \
            the policy permits no new orders (minimum price exceeds maximum notional)."
        );
        return Ok(());
    }

    let latency: Vec<_> = timings.iter().map(|(start, end)| end - start).collect();
    let intervals: Vec<_> = timings
        .windows(2)
        .map(|pair| pair[1].1 - pair[0].1)
        .collect();
    let order = profile
        .templates
        .iter()
        .find(|template| template.name == "NewOrder")
        .context("missing NewOrder template")?;
    println!(
        "{}-byte new orders, no stalls: first input to output handshake {latency:?} cycles.",
        order.frame_bytes
    );
    if intervals.is_empty() {
        println!("Throughput interval unavailable: policy permits only one consecutive admission.");
    } else {
        println!("Successive output handshakes {intervals:?} cycles apart.");
    }
    Ok(())
}

fn run_command(command: &mut Command, name: &str) -> Result<()> {
    let status = command
        .status()
        .with_context(|| format!("starting {name}"))?;
    ensure!(status.success(), "{name} exited with {status}");
    Ok(())
}

fn run_comparison(
    root: &Path,
    out: &Path,
    build: &Path,
    profile: &Profile,
    events: &[Event],
) -> Result<()> {
    let model = build.join(if cfg!(windows) {
        "gate_reference.exe"
    } else {
        "gate_reference"
    });
    run_command(
        Command::new("c++")
            .current_dir(root)
            .args([
                "-std=c++17",
                "-O2",
                "-Wall",
                "-Wextra",
                "-Wpedantic",
                "-Werror",
                "-I",
            ])
            .arg(out)
            .args([
                "model/main.cpp",
                "model/gate.cpp",
                "model/auth.cpp",
                "-lcrypto",
                "-o",
            ])
            .arg(&model),
        "C++ reference build (c++)",
    )?;

    run_command(
        Command::new("iverilog")
            .current_dir(root)
            .args(["-g2012", "-I"])
            .arg(out)
            .args(["-s", "stream_tb", "-o"])
            .arg(build.join("stream.vvp"))
            .args(["rtl/boundary_gate.sv", "tests/stream_tb.sv"]),
        "RTL build (iverilog)",
    )?;

    let commands = build.join("commands.txt");
    let reference = build.join("reference.txt");
    let layout = write_inputs(
        events,
        &Wire::new(profile),
        BufWriter::new(File::create(&commands)?),
        BufWriter::new(File::create(build.join("trace.txt"))?),
    )
    .context("writing the model commands and stream trace")?;
    run_command(
        Command::new(model)
            .current_dir(build)
            .stdin(File::open(commands)?)
            .stdout(File::create(&reference)?),
        "C++ reference",
    )?;

    let rtl = Command::new("vvp")
        .current_dir(build)
        .args(["stream.vvp", "+TRACE=trace.txt"])
        .stderr(Stdio::inherit())
        .output()
        .context("starting RTL simulator (vvp)")?;
    let rtl_stdout = String::from_utf8_lossy(&rtl.stdout);
    if !rtl.status.success() {
        let lines: Vec<_> = rtl_stdout.lines().collect();
        let tail = lines[lines.len().saturating_sub(4)..].join("\n");
        bail!("RTL simulator (vvp) exited with {}\n{tail}", rtl.status);
    }
    let reference = fs::read_to_string(reference).context("reading reference decisions")?;
    let measurements = compare(events, &layout, &reference, &rtl_stdout)?;
    print_measurements(measurements, layout.rtl_rows, profile)
}

pub fn run(root: &Path, out: &Path, profile: &Profile, seed: u64, groups: u32) -> Result<()> {
    let out = out
        .canonicalize()
        .with_context(|| format!("locating {}", out.display()))?;
    let mut events = read_examples(&out.join("examples.json"))?;
    append_random_sessions(&mut events, profile, seed, groups);
    append_probes(&mut events, profile)?;

    let build = root.join("build");
    fs::create_dir_all(&build).with_context(|| format!("creating {}", build.display()))?;
    let build = tempfile::Builder::new()
        .prefix("simulation-")
        .tempdir_in(build)?;
    match run_comparison(root, &out, build.path(), profile, &events) {
        Ok(()) => Ok(()),
        Err(error) => Err(error)
            .with_context(|| format!("simulation artifacts in {}", build.keep().display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile;

    fn alternate_profile() -> Profile {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut profile = profile::load(
            &root.join("schema/order-entry.xml"),
            &root.join("policy/default.json"),
        )
        .unwrap();
        profile.id = 42;
        profile.version = 9;
        for (index, template) in profile.templates.iter_mut().enumerate() {
            template.id = 71 + index as u16;
        }
        profile.policy.allowed_instruments = vec![37];
        profile.policy.max_quantity = 1;
        profile.policy.min_price = 500;
        profile.policy.max_price = 800;
        profile
    }

    #[test]
    fn probe_count_obeys_rate_capacity_and_notional() {
        for (rate, capacity, notional, expected) in [
            (1, 1, 500, 1),
            (1, 4, 500, 1),
            (4, 1, 500, 1),
            (2, 4, 500, 2),
            (4, 2, 500, 2),
            (4, 4, 500, 3),
            (4, 4, 499, 0),
        ] {
            let mut profile = alternate_profile();
            profile.policy.max_orders_per_window = rate;
            profile.policy.order_id_capacity = capacity;
            profile.policy.max_notional = notional;
            let wire = Wire::new(&profile);
            let mut events = Vec::new();
            append_random_sessions(&mut events, &profile, 17, 1);
            append_probes(&mut events, &profile).unwrap();
            let Operation::Frame(setup) = &events[1].operation else {
                panic!("missing random setup");
            };
            assert!(wire.authentication(&setup.bytes));

            let mut timing = Vec::new();
            let mut interruptions = Vec::new();
            for event in &events {
                if let Operation::Frame(frame) = &event.operation {
                    if event.name == "latency" && frame.forwarded == Some(true) {
                        timing.push(&frame.bytes);
                    }
                    if frame.interruption != Interruption::None {
                        interruptions.push(frame.interruption);
                    }
                }
            }
            assert_eq!(
                timing.len(),
                expected,
                "rate {rate}, capacity {capacity}, notional {notional}"
            );
            let expected_interruptions = if expected != 0 {
                vec![
                    Interruption::Kill,
                    Interruption::Reset,
                    Interruption::MissingLast,
                ]
            } else {
                vec![Interruption::MissingLast]
            };
            assert_eq!(interruptions, expected_interruptions);
            for (index, bytes) in timing.into_iter().enumerate() {
                let sequence = index as u32 + 1;
                assert_eq!(
                    bytes,
                    &wire.order(1, sequence, wire.default_order(sequence))
                );
            }
        }
    }
}
