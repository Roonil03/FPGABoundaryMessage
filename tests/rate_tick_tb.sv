`timescale 1ns/1ps
module rate_tick_tb;
    `include "profile.svh"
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

    integer fd, result, n, auth, byte_value, i, order_number;
    integer transfers = 0, before_transfer;
    reg [511:0] frame, delivered;
    reg [31:0] delivered_length;
    reg [1023:0] path;
    always @(posedge clk) begin
        if (out_valid && out_ready) begin
            transfers <= transfers + 1;
            delivered <= out_data;
            delivered_length <= out_length;
        end
    end

    task step;
        begin @(negedge clk); end
    endtask
    task quiet;
        begin
            if (out_valid !== 0 || out_data !== 0 || out_length !== 0)
                $fatal(1, "unexpected output");
        end
    endtask
    // Leave the complete frame waiting for its validation edge.
    task receive_frame;
        begin
            #1; // Let ready settle after reset or the preceding control change.
            result = $fscanf(fd, "%d%d", n, auth);
            if (result != 2 || n <= 0 || n > 64) $fatal(1, "bad test frame");
            frame = 0;
            for (i = 0; i < n; i = i + 1) begin
                if (in_ready !== 1) $fatal(1, "input unavailable");
                result = $fscanf(fd, "%h", byte_value);
                if (result != 1) $fatal(1, "missing test byte");
                frame[8*i+:8] = byte_value;
                in_data = byte_value;
                in_valid = 1;
                in_last = i == n-1;
                in_setup_auth_ok = in_last && auth;
                step;
                quiet;
                if (decision_valid !== 0) $fatal(1, "early validation");
            end
            in_valid = 0; in_last = 0; in_setup_auth_ok = 0;
        end
    endtask
    task admitted;
        begin
            if (decision_valid !== 1 || decision_forward !== 1 || decision_reason !== REASON_OK)
                $fatal(1, "expected admission, reason=%0d", decision_reason);
            pending;
        end
    endtask
    task pending;
        begin
            if (out_valid !== 1 || in_ready !== 0 || out_data !== frame || out_length !== n)
                $fatal(1, "pending packet bytes, length, or handshake changed");
        end
    endtask
    task deliver_once;
        begin
            before_transfer = transfers;
            out_ready = 1;
            step;
            if (transfers != before_transfer + 1 || delivered !== frame || delivered_length !== n)
                $fatal(1, "expected exactly one byte-exact transfer");
            // Keep ready high to catch a duplicate or resurrected packet.
            repeat (3) begin
                quiet;
                step;
                if (transfers != before_transfer + 1 || decision_valid !== 0)
                    $fatal(1, "duplicate transfer or decision after delivery");
            end
            quiet;
            out_ready = 0;
        end
    endtask
    task setup_session;
        begin
            rst_n = 0; step; rst_n = 1;
            receive_frame;
            step;
            if (decision_valid !== 1 || decision_forward !== 0 ||
                decision_reason !== REASON_SETUP_ACCEPTED || session_armed !== 1 ||
                accepted_in_window !== 0 || remembered_count !== 0)
                $fatal(1, "setup did not establish a fresh session");
            quiet;
        end
    endtask

    initial begin
        if (!$value$plusargs("TRACE=%s", path)) $fatal(1, "missing +TRACE");
        fd = $fopen(path, "r");
        if (!fd) $fatal(1, "cannot open trace");
        step;
        if (ORDER_ID_CAPACITY > MAX_ORDERS_PER_WINDOW) begin
            setup_session;
            for (order_number = 1; order_number <= MAX_ORDERS_PER_WINDOW; order_number = order_number + 1) begin
                receive_frame;
                step;
                admitted;
                if (accepted_in_window !== order_number || remembered_count !== order_number)
                    $fatal(1, "failed to fill the prior rate window");
                deliver_once;
            end
            // Prior window is full and a distinct ID still fits. Tick only on VALIDATE.
            receive_frame;
            if (accepted_in_window !== MAX_ORDERS_PER_WINDOW ||
                remembered_count >= ORDER_ID_CAPACITY)
                $fatal(1, "validation-tick precondition missing");
            rate_tick = 1;
            step;
            rate_tick = 0;
            admitted;
            if (accepted_in_window !== 1 || remembered_count !== MAX_ORDERS_PER_WINDOW + 1 ||
                expected_sequence !== MAX_ORDERS_PER_WINDOW + 2)
                $fatal(1, "tick/admission must charge one in the new window");
            deliver_once;
            if (accepted_in_window !== 1) $fatal(1, "delivery charged admission twice");
            $display("PASS: tick on validation after a full window admits and counts one");
        end else begin
            $display("SKIP: full-window validation tick needs capacity greater than the rate limit");
        end

        setup_session;
        receive_frame;
        step;
        admitted;
        if (accepted_in_window !== 1) $fatal(1, "stalled order was not charged at admission");
        before_transfer = transfers;
        repeat (3) begin step; pending; end
        rate_tick = 1;
        step;
        rate_tick = 0;
        pending;
        if (accepted_in_window !== 0 || transfers != before_transfer ||
            expected_sequence !== 2 || remembered_count !== 1)
            $fatal(1, "stalled-output tick did not clear only the rate window");
        repeat (3) begin
            step;
            pending;
            if (accepted_in_window !== 0 || transfers != before_transfer || decision_valid !== 0)
                $fatal(1, "stalled output was recounted or transferred");
        end
        deliver_once;
        if (accepted_in_window !== 0 || remembered_count !== 1 || expected_sequence !== 2)
            $fatal(1, "subsequent transfer changed admission state");
        $display("PASS: stalled-output tick clears count, preserves packet, and delivers exactly once");
        $fclose(fd);
        $finish;
    end
endmodule
