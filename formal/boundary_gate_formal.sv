`default_nettype none

module boundary_gate_formal #(
    parameter integer DATA_WIDTH = 8
) (
    input wire                    clk,
    input wire                    rst_n,
    input wire                    in_valid,
    input wire [DATA_WIDTH-1:0]   in_data,
    input wire [DATA_WIDTH/8-1:0] in_keep,
    input wire                    in_last,
    input wire                    in_setup_auth_ok,
    input wire                    rate_tick,
    input wire                    kill,
    input wire                    out_ready
);
    wire in_ready, out_valid, decision_valid, decision_forward, session_armed, killed;
    wire [511:0] out_data;
    wire [7:0] decision_reason;
    wire [31:0] out_length, session_epoch, expected_sequence, accepted_in_window, remembered_count;

    boundary_gate_wide #(.DATA_WIDTH(DATA_WIDTH)) dut (.*);

    logic past_valid = 1'b0;
    always @(posedge clk) begin
        past_valid <= 1'b1;
        if (!past_valid)
            assume (!rst_n);
        if (past_valid && rst_n && $past(rst_n && in_valid && !in_ready)) begin
            assume (in_valid);
            assume ({in_data, in_keep, in_last, in_setup_auth_ok} ==
                    $past({in_data, in_keep, in_last, in_setup_auth_ok}));
        end
    end
endmodule

`default_nettype wire
