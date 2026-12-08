def counts($module):
    $module.cells | to_entries | group_by(.value.type) |
    map({key: .[0].value.type, value: length}) | from_entries;

def mapped_ffs($module; $bits):
    $module.cells | [.[] | select(.type == "TRELLIS_FF") |
        .connections.Q[0] as $q | select($bits | index($q))] | length;

$harness[0].modules.placement_harness as $mapped |
$routed[0] as $report |
($report.fmax | to_entries) as $clocks |
(if ($clocks | length) != 1 then error("expected one routed clock") else $clocks[0] end) as $clock |
("posedge " + $clock.key) as $clock_edge |
([$report.critical_paths[] | select(.from == $clock_edge and .to == $clock_edge)] |
    if length != 1 then error("expected one rising-edge synchronous critical path") else .[0] end) as $critical |
($critical.path | map(.delay) | add) as $path_ns |
($mapped.netnames | to_entries |
    map(select(.key | test("^source_(rst_n|valid|last|auth|tick|kill|ready|data|keep)$")) | .value.bits[])) as $source_bits |
$mapped.netnames.sink.bits as $sink_bits |
mapped_ffs($mapped; $sink_bits[:512]) as $payload_ffs |
(if $payload_ffs != 512 then error("expected 512 distinct captured payload flip-flops") else . end) |
{
    data_width_bits: $width,
    harness_ingress: (if $width == 8 then "legacy-byte-keep-high" else "explicit-keep" end),
    core_top: $core_top,
    yosys_core_cells: counts($core[0].modules[$core_top]),
    yosys_harness_cells: counts($mapped),
    yosys_harness_boundary_ffs: {
        source: mapped_ffs($mapped; $source_bits),
        sink: mapped_ffs($mapped; $sink_bits),
        payload_sink: $payload_ffs
    },
    nextpnr_utilization: $report.utilization,
    synchronous_timing: {
        clock: $clock.key,
        target_mhz: $clock.value.constraint,
        achieved_mhz: $clock.value.achieved,
        period_ns: (1000 / $clock.value.constraint),
        critical_path_ns: $path_ns,
        setup_slack_ns: (1000 / $clock.value.constraint - $path_ns),
        meets_target: ($clock.value.achieved >= $clock.value.constraint),
        launch: $critical.path[0].to,
        capture: $critical.path[-1].to,
        delay_by_type_ns: ($critical.path | group_by(.type) |
            map({key: .[0].type, value: (map(.delay) | add)}) | from_entries)
    }
}
