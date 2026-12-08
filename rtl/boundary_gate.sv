`default_nettype none

module boundary_gate (
    input  wire          clk,
    input  wire          rst_n,
    input  wire          in_valid,
    output wire          in_ready,
    input  wire [7:0]    in_data,
    input  wire          in_last,
    input  wire          in_setup_auth_ok,
    input  wire          rate_tick,
    input  wire          kill,

`ifdef BOUNDARY_GATE_RUNTIME_POLICY
    input  wire [31:0]   policy_max_quantity,
    input  wire [63:0]   policy_min_price,
    input  wire [63:0]   policy_max_price,
    input  wire [63:0]   policy_max_notional,
    input  wire [15:0]   policy_max_orders_per_window,
    input  wire [15:0]   policy_order_id_capacity,
    input  wire [`BOUNDARY_GATE_INSTRUMENT_SLOTS*16-1:0] policy_instruments,
`endif

    output wire          out_valid,
    input  wire          out_ready,
    output wire [511:0]  out_data,
    output wire [31:0]   out_length,

    output logic         decision_valid,
    output logic [7:0]   decision_reason,
    output logic         decision_forward,
    output logic         session_armed,
    output logic [31:0]  session_epoch,
    output logic [31:0]  expected_sequence,
    output logic         killed,
    output logic [31:0]  accepted_in_window,
    output logic [31:0]  remembered_count
);
    boundary_gate_wide #(.DATA_WIDTH(8)) core (.in_keep(1'b1), .*);
endmodule

module boundary_gate_wide #(
    parameter integer DATA_WIDTH = 8
) (
    input  wire                    clk,
    input  wire                    rst_n,
    input  wire                    in_valid,
    output wire                    in_ready,
    input  wire [DATA_WIDTH-1:0]   in_data,
    input  wire [DATA_WIDTH/8-1:0] in_keep,
    input  wire                    in_last,
    input  wire                    in_setup_auth_ok,
    input  wire                    rate_tick,
    input  wire                    kill,

`ifdef BOUNDARY_GATE_RUNTIME_POLICY
    input  wire [31:0]   policy_max_quantity,
    input  wire [63:0]   policy_min_price,
    input  wire [63:0]   policy_max_price,
    input  wire [63:0]   policy_max_notional,
    input  wire [15:0]   policy_max_orders_per_window,
    input  wire [15:0]   policy_order_id_capacity,
    input  wire [`BOUNDARY_GATE_INSTRUMENT_SLOTS*16-1:0] policy_instruments,
`endif

    output wire          out_valid,
    input  wire          out_ready,
    output wire [511:0]  out_data,
    output wire [31:0]   out_length,

    output logic         decision_valid,
    output logic [7:0]   decision_reason,
    output logic         decision_forward,
    output logic         session_armed,
    output logic [31:0]  session_epoch,
    output logic [31:0]  expected_sequence,
    output logic         killed,
    output logic [31:0]  accepted_in_window,
    output logic [31:0]  remembered_count
);
    `include "profile.svh"

`ifdef BOUNDARY_GATE_RUNTIME_POLICY
    localparam integer ID_STORAGE_CAPACITY = `BOUNDARY_GATE_ID_STORAGE_CAPACITY;
`else
    localparam integer ID_STORAGE_CAPACITY = ORDER_ID_CAPACITY;
    wire [31:0] policy_max_quantity = MAX_QUANTITY;
    wire [63:0] policy_min_price = MIN_PRICE;
    wire [63:0] policy_max_price = MAX_PRICE;
    wire [63:0] policy_max_notional = MAX_NOTIONAL;
    wire [15:0] policy_max_orders_per_window = 16'(MAX_ORDERS_PER_WINDOW);
    wire [15:0] policy_order_id_capacity = 16'(ORDER_ID_CAPACITY);
`endif

    localparam integer INPUT_BYTES = DATA_WIDTH / 8;
    localparam integer SIZE_BITS = $clog2(MAX_FRAME_BYTES + 2);
    localparam logic [SIZE_BITS-1:0] FRAME_CAPACITY = SIZE_BITS'(MAX_FRAME_BYTES);
    localparam logic [SIZE_BITS-1:0] OVERSIZE = FRAME_CAPACITY + 1'b1;
    localparam logic [31:0] LAST_SEQUENCE = 32'hffff_ffff;

    typedef enum logic [1:0] {RECEIVE, VALIDATE, EMIT} state_t;
    state_t state;
    wire [511:0] frame_data;
    logic [SIZE_BITS-1:0] frame_size;
    logic setup_auth_ok;
    logic [31:0] remembered_ids [0:ID_STORAGE_CAPACITY-1];

    // A transport must hold the data, keep mask, and both sidebands
    // stable through a stall. The trusted verifier supplies authentication on
    // the last beat of the exact frame it checked.
    assign in_ready = rst_n && state == RECEIVE;
    wire receive_beat = in_valid && in_ready;
    wire effective_kill = killed || kill;
    wire keep_is_prefix = in_keep != '0 && (in_keep & (in_keep + 1'b1)) == '0;
    wire valid_input_keep = in_last ? keep_is_prefix : (&in_keep);
    wire capture_beat = receive_beat && valid_input_keep && frame_size < FRAME_CAPACITY;
    logic [SIZE_BITS-1:0] input_byte_count;
    always @* begin
        input_byte_count = '0;
        for (integer lane = 0; lane < INPUT_BYTES; lane = lane + 1)
            input_byte_count = input_byte_count + SIZE_BITS'(in_keep[lane]);
    end

    wire finish_emit = effective_kill || !session_armed || out_ready;
    wire clear_frame = (state == VALIDATE && !admit) || (state == EMIT && finish_emit) ||
                       (state != RECEIVE && state != VALIDATE && state != EMIT);
    wire [DATA_WIDTH-1:0] masked_input;
    for (genvar lane = 0; lane < INPUT_BYTES; lane = lane + 1) begin : mask_lane
        assign masked_input[8*lane +: 8] = in_keep[lane] ? in_data[8*lane +: 8] : 8'b0;
    end

    if (DATA_WIDTH != 8 && DATA_WIDTH != 32 && DATA_WIDTH != 64) begin : unsupported_width
        initial $fatal(1, "DATA_WIDTH must be 8, 32, or 64");
    end

    // Every continuing beat fills a word. A terminal partial beat occupies
    // the same aligned slot with its unused lanes cleared.
    for (genvar slot = 0; slot < MAX_FRAME_BYTES/INPUT_BYTES; slot = slot + 1) begin : frame_slot
        logic [DATA_WIDTH-1:0] data;
        always @(posedge clk or negedge rst_n) begin
            if (!rst_n)
                data <= '0;
            else if (clear_frame)
                data <= '0;
            else if (capture_beat && frame_size == SIZE_BITS'(slot*INPUT_BYTES))
                data <= masked_input;
        end
        assign frame_data[DATA_WIDTH*slot +: DATA_WIDTH] = data;
    end

    // One transfer commits the whole packet. Byte zero is the least
    // significant byte, and out_length gives the number of meaningful bytes.
    assign out_valid = rst_n && state == EMIT && session_armed && !effective_kill;
    assign out_data = out_valid ? frame_data : '0;
    assign out_length = out_valid ? 32'(frame_size) : '0;

    wire [31:0] declared_length = {
        frame_data[8*(MESSAGE_LENGTH_OFFSET+0) +: 8],
        frame_data[8*(MESSAGE_LENGTH_OFFSET+1) +: 8],
        frame_data[8*(MESSAGE_LENGTH_OFFSET+2) +: 8],
        frame_data[8*(MESSAGE_LENGTH_OFFSET+3) +: 8]
    };
    wire [15:0] encoding = {
        frame_data[8*(ENCODING_TYPE_OFFSET+0) +: 8],
        frame_data[8*(ENCODING_TYPE_OFFSET+1) +: 8]
    };
    wire [15:0] block_length = frame_data[8*BLOCK_LENGTH_OFFSET +: 16];
    wire [15:0] template_id = frame_data[8*TEMPLATE_ID_OFFSET +: 16];
    wire [15:0] schema_id = frame_data[8*SCHEMA_ID_OFFSET +: 16];
    wire [15:0] version = frame_data[8*VERSION_OFFSET +: 16];
    wire [31:0] epoch = frame_data[8*EPOCH_OFFSET +: 32];
    wire [31:0] sequence_number = frame_data[8*SEQUENCE_OFFSET +: 32];

    wire is_setup = template_id == SETUP_TEMPLATE_ID;
    wire is_new_order = template_id == NEW_ORDER_TEMPLATE_ID;
    wire is_cancel = template_id == CANCEL_TEMPLATE_ID;
    wire is_heartbeat = template_id == HEARTBEAT_TEMPLATE_ID;

    wire [31:0] order_id = is_cancel ? frame_data[8*CANCEL_ORDER_ID_OFFSET +: 32] :
                                      frame_data[8*NEW_ORDER_ORDER_ID_OFFSET +: 32];
    wire [15:0] instrument = frame_data[8*NEW_ORDER_INSTRUMENT_OFFSET +: 16];
    wire [7:0] side = frame_data[8*NEW_ORDER_SIDE_OFFSET +: 8];
    wire [31:0] quantity = frame_data[8*NEW_ORDER_QUANTITY_OFFSET +: 32];
    wire [63:0] price = frame_data[8*NEW_ORDER_PRICE_OFFSET +: 64];
    wire [95:0] notional = {64'd0, quantity} * {32'd0, price};
    wire [31:0] window_count = rate_tick ? 32'd0 : accepted_in_window;

`ifdef BOUNDARY_GATE_RUNTIME_POLICY
    logic instrument_permitted;
    always @* begin
        instrument_permitted = 1'b0;
        for (integer slot = 0; slot < `BOUNDARY_GATE_INSTRUMENT_SLOTS; slot = slot + 1) begin
            // The generator reserves zero, so unused slots can be zero-filled.
            if (instrument != 0 && instrument == policy_instruments[16*slot +: 16])
                instrument_permitted = 1'b1;
        end
    end
`else
    wire instrument_permitted = allowed_instrument(instrument);
`endif

    logic known_template;
    logic [15:0] required_block_length;
    logic [SIZE_BITS-1:0] required_frame_size;
    always @* begin
        known_template = 1'b1;
        required_block_length = '0;
        required_frame_size = '0;
        case (template_id)
            SETUP_TEMPLATE_ID: begin
                required_block_length = SETUP_BLOCK_LENGTH;
                required_frame_size = SETUP_FRAME_BYTES;
            end
            NEW_ORDER_TEMPLATE_ID: begin
                required_block_length = NEW_ORDER_BLOCK_LENGTH;
                required_frame_size = NEW_ORDER_FRAME_BYTES;
            end
            CANCEL_TEMPLATE_ID: begin
                required_block_length = CANCEL_BLOCK_LENGTH;
                required_frame_size = CANCEL_FRAME_BYTES;
            end
            HEARTBEAT_TEMPLATE_ID: begin
                required_block_length = HEARTBEAT_BLOCK_LENGTH;
                required_frame_size = HEARTBEAT_FRAME_BYTES;
            end
            default: known_template = 1'b0;
        endcase
    end

    logic order_id_seen;
    always @* begin
        order_id_seen = 1'b0;
        for (integer slot = 0; slot < ID_STORAGE_CAPACITY; slot = slot + 1) begin
            if (slot < remembered_count && remembered_ids[slot] == order_id)
                order_id_seen = 1'b1;
        end
    end

    wire valid_length = frame_size >= MIN_FRAME_BYTES && frame_size <= FRAME_CAPACITY &&
                        declared_length == 32'(frame_size);
    wire valid_schema = schema_id == SCHEMA_ID && version == SCHEMA_VERSION;
    wire valid_block = block_length == required_block_length && frame_size == required_frame_size;
    wire valid_side = side == SIDE_BUY || side == SIDE_SELL;

    logic [7:0] reason;
    logic admit;
    logic open_session;
    logic close_session;
    logic consume_sequence;
    always @* begin
        admit = 1'b0;
        open_session = 1'b0;
        close_session = 1'b0;
        consume_sequence = 1'b0;

        if (!valid_length)
            reason = REASON_FRAME_LENGTH;
        else if (encoding != ENCODING_TYPE)
            reason = REASON_ENCODING;
        else if (!valid_schema)
            reason = REASON_SCHEMA;
        else if (!known_template)
            reason = REASON_TEMPLATE;
        else if (!valid_block)
            reason = REASON_BLOCK_LENGTH;
        else if (is_setup) begin
            if (sequence_number != 0)
                reason = REASON_SETUP_SEQ;
            else if (epoch <= session_epoch)
                reason = REASON_EPOCH;
            else if (setup_auth_ok) begin
                reason = session_epoch == 0 ? REASON_SETUP_ACCEPTED : REASON_RECOVERED;
                open_session = 1'b1;
            end else begin
                reason = REASON_AUTH;
                close_session = 1'b1;
            end
        end else if (!session_armed)
            reason = REASON_UNARMED;
        else if (epoch != session_epoch)
            reason = REASON_EPOCH;
        else if (sequence_number == 0)
            reason = REASON_STALE_SEQ;
        else if (sequence_number < expected_sequence)
            reason = sequence_number == expected_sequence - 1'b1 ? REASON_DUPLICATE_SEQ : REASON_STALE_SEQ;
        else if (sequence_number > expected_sequence) begin
            reason = REASON_GAP;
            close_session = 1'b1;
        end else if (sequence_number == LAST_SEQUENCE) begin
            reason = REASON_SEQ_EXHAUSTED;
            close_session = 1'b1;
        end else begin
            consume_sequence = 1'b1;
            reason = REASON_OK;
            if (!is_heartbeat) begin
                if (effective_kill)
                    reason = REASON_KILLED;
                else if (order_id == 0 || (is_new_order && !valid_side))
                    reason = REASON_FIELD;
                else if (is_cancel) begin
                    if (order_id_seen)
                        admit = 1'b1;
                    else
                        reason = REASON_UNKNOWN_ID;
                end else if (order_id_seen)
                    reason = REASON_DUPLICATE_ID;
                else if (!instrument_permitted)
                    reason = REASON_INSTRUMENT;
                else if (quantity == 0 || quantity > policy_max_quantity)
                    reason = REASON_QUANTITY;
                else if (notional[95:64] != 0)
                    reason = REASON_OVERFLOW;
                else if (price == 0 || price < policy_min_price || price > policy_max_price)
                    reason = REASON_PRICE;
                else if (notional[63:0] > policy_max_notional)
                    reason = REASON_NOTIONAL;
                else if (window_count >= 32'(policy_max_orders_per_window))
                    reason = REASON_RATE;
                else if (remembered_count >= 32'(policy_order_id_capacity) ||
                         remembered_count >= ID_STORAGE_CAPACITY)
                    reason = REASON_CAPACITY;
                else
                    admit = 1'b1;
            end
        end
    end

    always @(posedge clk or negedge rst_n) begin
        if (!rst_n) begin
            state <= RECEIVE;
            frame_size <= '0;
            setup_auth_ok <= 1'b0;
            decision_valid <= 1'b0;
            decision_reason <= REASON_OK;
            decision_forward <= 1'b0;
            session_armed <= 1'b0;
            session_epoch <= '0;
            expected_sequence <= '0;
            killed <= 1'b0;
            accepted_in_window <= '0;
            remembered_count <= '0;
        end else begin
            decision_valid <= 1'b0;
            decision_forward <= 1'b0;
            if (kill)
                killed <= 1'b1;
            if (rate_tick)
                accepted_in_window <= '0;

            case (state)
                RECEIVE: if (receive_beat) begin
                    // One sentinel rejects malformed masks and oversized frames.
                    // Further beats drain until the transport marks the end.
                    if (capture_beat)
                        frame_size <= frame_size + input_byte_count;
                    else
                        frame_size <= OVERSIZE;
                    if (in_last) begin
                        setup_auth_ok <= in_setup_auth_ok;
                        state <= VALIDATE;
                    end
                end
                VALIDATE: begin
                    decision_valid <= 1'b1;
                    decision_reason <= reason;
                    decision_forward <= admit;
                    setup_auth_ok <= 1'b0;

                    if (open_session) begin
                        session_armed <= 1'b1;
                        session_epoch <= epoch;
                        expected_sequence <= 32'd1;
                        accepted_in_window <= '0;
                        remembered_count <= '0;
                    end else if (close_session)
                        session_armed <= 1'b0;
                    else if (consume_sequence)
                        expected_sequence <= expected_sequence + 1'b1;

                    // Charge for admission. A later kill discards the pending
                    // packet and leaves admission state inaccessible to traffic
                    // until hard reset clears the sticky kill.
                    if (admit) begin
                        if (is_new_order) begin
                            remembered_count <= remembered_count + 1'b1;
                            accepted_in_window <= window_count + 1'b1;
                        end
                        state <= EMIT;
                    end else begin
                        frame_size <= '0;
                        state <= RECEIVE;
                    end
                end
                EMIT: if (finish_emit) begin
                    frame_size <= '0;
                    state <= RECEIVE;
                end
                default: begin
                    frame_size <= '0;
                    setup_auth_ok <= 1'b0;
                    session_armed <= 1'b0;
                    state <= RECEIVE;
                end
            endcase
        end
    end

    // The logical count masks unused entries, including those from old epochs.
    always @(posedge clk) begin
        if (rst_n && state == VALIDATE && admit && is_new_order)
            remembered_ids[remembered_count] <= order_id;
    end

`ifdef FORMAL
    `include "boundary_gate_properties.svh"
`endif
endmodule

`default_nettype wire
