    // Track one arbitrary byte rather than instantiating another packet buffer.
    (* anyconst *) logic [$clog2(MAX_FRAME_BYTES)-1:0] formal_byte_index;
    wire [SIZE_BITS-1:0] formal_slot_offset = SIZE_BITS'((formal_byte_index / INPUT_BYTES) * INPUT_BYTES);
    wire formal_lane_kept = in_keep[formal_byte_index % INPUT_BYTES];
    logic [7:0] formal_byte;
    logic formal_seen_byte;
    logic formal_seen_last;
    logic formal_last_auth;
    logic formal_bad_frame;
    logic formal_admitted;
    logic [31:0] formal_authenticated_epoch;
    logic formal_past_valid = 1'b0;
    logic previous_stall;
    always @(posedge clk) previous_stall <= rst_n && out_valid && !out_ready;

    // Keep the four cover predicates visible to Yosys's bounded SAT queries.
    (* keep *) wire cover_new = out_valid && out_ready && is_new_order;
    (* keep *) wire cover_cancel = out_valid && out_ready && is_cancel;
    (* keep *) wire cover_stall_resume = formal_past_valid && rst_n && previous_stall &&
                                         out_valid && out_ready;
    (* keep *) wire cover_stall_kill = formal_past_valid && rst_n && previous_stall &&
                                       kill && !out_valid;

    // Following a missing lane with a present lane violates the prefix rule.
    // The harness leaves every keep pattern unconstrained on transferred beats.
    logic formal_bad_keep;
    always @* begin
        formal_bad_keep = in_keep == '0 || (!in_last && in_keep != '1);
        for (integer lane = 1; lane < INPUT_BYTES; lane = lane + 1)
            if (in_keep[lane] && !in_keep[lane-1])
                formal_bad_keep = 1'b1;
    end

    wire formal_known_frame = !formal_bad_frame && valid_length && encoding == ENCODING_TYPE && valid_schema &&
                              known_template && valid_block;
    wire formal_verified_setup = !formal_bad_frame && valid_length && encoding == ENCODING_TYPE && valid_schema &&
                                 is_setup && block_length == SETUP_BLOCK_LENGTH &&
                                 frame_size == SETUP_FRAME_BYTES && sequence_number == 0 &&
                                 epoch > session_epoch && formal_last_auth;

    always @(posedge clk or negedge rst_n) begin
        if (!rst_n) begin
            formal_byte <= '0;
            formal_seen_byte <= 1'b0;
            formal_seen_last <= 1'b0;
            formal_last_auth <= 1'b0;
            formal_bad_frame <= 1'b0;
            formal_admitted <= 1'b0;
            formal_authenticated_epoch <= '0;
        end else begin
            if (state == RECEIVE && frame_size == 0) begin
                formal_seen_byte <= 1'b0;
                formal_seen_last <= 1'b0;
                formal_bad_frame <= 1'b0;
                formal_admitted <= 1'b0;
            end
            if (receive_beat) begin
                if (formal_bad_keep)
                    formal_bad_frame <= 1'b1;
                if (frame_size == formal_slot_offset && formal_lane_kept && !formal_bad_keep) begin
                    formal_byte <= in_data[8*(formal_byte_index % INPUT_BYTES) +: 8];
                    formal_seen_byte <= 1'b1;
                end
                if (in_last) begin
                    formal_seen_last <= 1'b1;
                    formal_last_auth <= in_setup_auth_ok;
                end
            end
            if (state == VALIDATE) begin
                formal_admitted <= admit;
                if (formal_verified_setup)
                    formal_authenticated_epoch <= epoch;
            end
        end
    end

    always @(posedge clk) begin
        formal_past_valid <= 1'b1;

        if (!rst_n || !session_armed || effective_kill) begin
            assert (!out_valid && out_data == 0 && out_length == 0);
        end

        if (rst_n) begin
            assert (frame_size <= OVERSIZE);
            if (state == RECEIVE && frame_size != OVERSIZE)
                assert (frame_size % INPUT_BYTES == 0);
            if (formal_bad_frame && (state != RECEIVE || frame_size != 0))
                assert (frame_size == OVERSIZE);
            assert (remembered_count <= ORDER_ID_CAPACITY);
            assert (accepted_in_window <= MAX_ORDERS_PER_WINDOW);
            assert (session_epoch == formal_authenticated_epoch);
            if (session_armed)
                assert (session_epoch != 0 && expected_sequence != 0);
            if (frame_size != OVERSIZE) begin
                if (formal_byte_index < frame_size) begin
                    assert (formal_seen_byte);
                    assert (frame_data[8*formal_byte_index +: 8] == formal_byte);
                end else
                    assert (frame_data[8*formal_byte_index +: 8] == 0);
            end

            if (state == VALIDATE) begin
                assert (formal_seen_last);
                assert (setup_auth_ok == formal_last_auth);
                assert (open_session == formal_verified_setup);
                if (formal_bad_frame)
                    assert (reason == REASON_FRAME_LENGTH && !admit && !consume_sequence && !close_session);
                if (admit) begin
                    assert (formal_known_frame);
                    assert (session_armed && !effective_kill && epoch == session_epoch);
                    assert (sequence_number == expected_sequence && sequence_number != 0 &&
                            sequence_number != LAST_SEQUENCE);
                    assert ((is_cancel || is_new_order) && order_id != 0);
                    if (is_cancel)
                        assert (order_id_seen);
                    if (is_new_order) begin
                        assert (valid_side && !order_id_seen && allowed_instrument(instrument));
                        assert (quantity != 0 && quantity <= MAX_QUANTITY);
                        assert (price != 0 && price >= MIN_PRICE && price <= MAX_PRICE);
                        assert (notional[95:64] == 0 && notional[63:0] <= MAX_NOTIONAL);
                        assert (window_count < MAX_ORDERS_PER_WINDOW);
                        assert (remembered_count < ORDER_ID_CAPACITY);
                    end
                end
            end

            if (state == EMIT) begin
                assert (formal_seen_last && formal_admitted && session_armed);
                assert (!in_ready);
            end
            if (out_valid) begin
                assert (out_length == declared_length);
                assert (out_length == NEW_ORDER_FRAME_BYTES || out_length == CANCEL_FRAME_BYTES);
                if (formal_byte_index < out_length) begin
                    assert (formal_seen_byte);
                    assert (out_data[8*formal_byte_index +: 8] == formal_byte);
                end else
                    assert (out_data[8*formal_byte_index +: 8] == 0);
            end
        end

        if (formal_past_valid && rst_n && $past(rst_n)) begin
            if ($past(kill || killed))
                assert (killed);
            if ($past(state == RECEIVE && !(receive_beat && in_last)))
                assert (!decision_valid && !out_valid);
            if ($past(receive_beat && formal_bad_keep)) begin
                assert (frame_size == OVERSIZE);
                if (!$past(in_last))
                    assert (state == RECEIVE && in_ready);
            end
            if ($past(state == VALIDATE)) begin
                assert (decision_valid && decision_forward == $past(admit));
                if (!$past(admit))
                    assert (!out_valid && state == RECEIVE);
                if ($past(formal_bad_frame))
                    assert (decision_reason == REASON_FRAME_LENGTH && !decision_forward);
                if (!$past(formal_known_frame)) begin
                    assert (session_armed == $past(session_armed));
                    assert (session_epoch == $past(session_epoch));
                    assert (expected_sequence == $past(expected_sequence));
                    assert (remembered_count == $past(remembered_count));
                end
            end
            if ($past(out_valid && !out_ready) && !effective_kill) begin
                assert (out_valid);
                assert (out_data == $past(out_data));
                assert (out_length == $past(out_length));
            end
            if ($past(out_valid && out_ready))
                assert (state == RECEIVE && !out_valid);
            if ($past(state == EMIT && effective_kill))
                assert (state == RECEIVE && !out_valid);
        end

        cover (cover_new);
        cover (cover_cancel);
        cover (cover_stall_resume);
        cover (cover_stall_kill);
    end
