`timescale 1ns/1ps
module stream_tb;
    reg clk = 0;
    always #5 clk = ~clk;
    reg rst_n = 0, in_valid = 0, in_last = 0, in_setup_auth_ok = 0;
    reg [7:0] in_data = 0;
    reg rate_tick = 0, kill = 0, out_ready = 0;
    wire in_ready, out_valid, decision_valid, decision_forward, session_armed, killed;
    wire [511:0] out_data;
    wire [31:0] out_length, session_epoch, expected_sequence, accepted_in_window, remembered_count;
    wire [7:0] decision_reason;
    boundary_gate dut (.*);

    integer cycles = 0, transfers = 0, last_transfer = -1;
    reg [511:0] delivered;
    reg [31:0] delivered_length;
    always @(posedge clk) begin
        cycles <= cycles + 1;
        if (out_valid && out_ready) begin
            transfers <= transfers + 1;
            last_transfer <= cycles + 1;
            delivered <= out_data;
            delivered_length <= out_length;
        end
    end

    integer fd, result, opcode, n, auth, stall, bubbles, mode, byte_value, i;
    integer prior_transfers, first_edge, admitted;
    reg [7:0] reason;
    reg [511:0] observed;
    reg [31:0] observed_len;
    reg [1023:0] path;
    task step;
        begin @(negedge clk); end
    endtask
    task output_quiet;
        begin
            if (out_valid !== 0 || out_data !== 0 || out_length !== 0)
                $fatal(1, "unexpected downstream output at cycle %0d", cycles);
        end
    endtask

    initial begin
        if (!$value$plusargs("TRACE=%s", path)) $fatal(1, "missing +TRACE");
        fd = $fopen(path, "r");
        if (!fd) $fatal(1, "cannot open trace");
        step;
        rst_n = 1;
        while ($fscanf(fd, "%d", opcode) == 1) begin
            prior_transfers = transfers;
            reason = 0;
            first_edge = -1;
            #1; // Allow continuous ready/valid logic to settle after a control change.
            case (opcode)
                0: begin rst_n = 0; step; rst_n = 1; end
                1: begin kill = 1; step; kill = 0; end
                2: begin rate_tick = 1; step; rate_tick = 0; end
                3: begin
                    result = $fscanf(fd, "%d%d%d%d%d", n, auth, stall, bubbles, mode);
                    if (result != 5 || n <= 0) $fatal(1, "bad frame metadata");
                    for (i=0; i<n; i=i+1) begin
                        if (bubbles && i % 7 == 3) begin
                            in_valid = 0; step; output_quiet;
                        end
                        if (in_ready !== 1) $fatal(1, "input unavailable between frames");
                        result = $fscanf(fd, "%h", byte_value);
                        if (result != 1) $fatal(1, "missing input byte");
                        in_data = byte_value;
                        in_valid = 1;
                        in_last = i == n-1 && mode != 3;
                        in_setup_auth_ok = in_last ? auth : !auth;
                        if (i == 0) first_edge = cycles + 1;
                        step;
                        output_quiet;
                        if (decision_valid !== 0) $fatal(1, "decision before validation");
                    end
                    in_valid = 0; in_last = 0; in_setup_auth_ok = 0;
                    if (mode == 3) begin
                        repeat (12) begin
                            step; output_quiet;
                            if (decision_valid !== 0) $fatal(1, "decision without last");
                        end
                        rst_n = 0; step; rst_n = 1;
                    end else begin
                        step;
                        if (decision_valid !== 1) $fatal(1, "missing frame decision");
                        reason = decision_reason;
                        admitted = decision_forward;
                        if (out_valid !== decision_forward) $fatal(1, "output/decision mismatch");
                        if (admitted) begin
                            observed = out_data; observed_len = out_length;
                            repeat (stall) begin
                                step;
                                if (out_valid !== 1 || in_ready !== 0 ||
                                    out_data !== observed || out_length !== observed_len)
                                    $fatal(1, "stalled frame changed");
                            end
                            if (mode == 1) kill = 1;
                            if (mode == 2) rst_n = 0;
                            out_ready = 1;
                            #1;
                            if (mode != 0) output_quiet;
                            step;
                            kill = 0; rst_n = 1; out_ready = 0;
                            if (transfers - prior_transfers != (mode == 0))
                                $fatal(1, "incorrect packet transfer count");
                        end else begin
                            output_quiet;
                            if (mode != 0) $fatal(1, "revocation case needs admission");
                        end
                    end
                end
                default: $fatal(1, "unknown opcode");
            endcase
            $write("ROW %0d %0d %0d %0d %0d %0d %0d ", reason, session_armed,
                killed, session_epoch, expected_sequence, remembered_count, accepted_in_window);
            if (transfers == prior_transfers) $write("-");
            else begin
                if (delivered_length !== n || delivered_length > 64) $fatal(1, "output length");
                for (i=0; i<delivered_length; i=i+1) $write("%02x", delivered[8*i+:8]);
            end
            $display(" %0d %0d", first_edge, transfers == prior_transfers ? -1 : last_transfer);
        end
        $finish;
    end
endmodule
