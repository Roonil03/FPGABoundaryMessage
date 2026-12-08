`default_nettype none

module placement_harness #(
    parameter integer DATA_WIDTH = 8
) (
    input  wire                    clk,
    input  wire                    rst_n,
    input  wire                    in_valid,
    input  wire [DATA_WIDTH-1:0]   in_data,
    input  wire [DATA_WIDTH/8-1:0] in_keep,
    input  wire                    in_last,
    input  wire                    in_setup_auth_ok,
    input  wire                    rate_tick,
    input  wire                    kill,
    input  wire                    out_ready,
    input  wire                    capture,
    input  wire [6:0]              probe_index,
    output wire [7:0]              probe_data
);
    reg source_rst_n, source_valid, source_last, source_auth;
    reg source_tick, source_kill, source_ready;
    reg [DATA_WIDTH-1:0] source_data;
    reg [DATA_WIDTH/8-1:0] source_keep;

    always @(posedge clk) begin
        source_rst_n <= rst_n;
        source_valid <= in_valid;
        source_data  <= in_data;
        source_keep  <= in_keep;
        source_last  <= in_last;
        source_auth  <= in_setup_auth_ok;
        source_tick  <= rate_tick;
        source_kill  <= kill;
        source_ready <= out_ready;
    end

    wire in_ready, out_valid, decision_valid, decision_forward, session_armed, killed;
    wire [7:0] decision_reason;
    wire [31:0] out_length, session_epoch, expected_sequence, accepted_in_window, remembered_count;
    wire [511:0] out_data;

    boundary_gate_wide #(.DATA_WIDTH(DATA_WIDTH)) dut (
        .clk(clk),
        .rst_n(source_rst_n),
        .in_valid(source_valid),
        .in_ready(in_ready),
        .in_data(source_data),
        // The legacy byte entry ties its single keep bit high.
        .in_keep(DATA_WIDTH == 8 ? 1'b1 : source_keep),
        .in_last(source_last),
        .in_setup_auth_ok(source_auth),
        .rate_tick(source_tick),
        .kill(source_kill),
        .out_valid(out_valid),
        .out_ready(source_ready),
        .out_data(out_data),
        .out_length(out_length),
        .decision_valid(decision_valid),
        .decision_reason(decision_reason),
        .decision_forward(decision_forward),
        .session_armed(session_armed),
        .session_epoch(session_epoch),
        .expected_sequence(expected_sequence),
        .killed(killed),
        .accepted_in_window(accepted_in_window),
        .remembered_count(remembered_count)
    );

    // Capture all outputs on the same edge. Hold capture low to scan that
    // snapshot through eight package pins, starting with payload byte zero.
    reg [685:0] sink;
    wire [687:0] probe_bytes = {2'b00, sink};
    always @(posedge clk) begin
        if (capture) begin
            sink <= {remembered_count, accepted_in_window, killed,
                     expected_sequence, session_epoch, session_armed,
                     decision_forward, decision_reason, decision_valid,
                     out_valid, in_ready, out_length, out_data};
        end
    end
    assign probe_data = probe_index < 7'd86 ? probe_bytes[8*probe_index +: 8] : 8'h00;
endmodule

`default_nettype wire
