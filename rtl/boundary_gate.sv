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
    parameter integer DATA_WIDTH = 8,
    parameter integer NOTIONAL_PIPELINE = 0,
    parameter integer FRAME_SLOTS = 1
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
    wire [SIZE_BITS-1:0] frame_size, ingress_size;
    wire setup_auth_ok;
    logic [31:0] remembered_ids [0:ID_STORAGE_CAPACITY-1];

    // A transport must hold the data, keep mask, and both sidebands
    // stable through a stall. The trusted verifier supplies authentication on
    // the last beat of the exact frame it checked.
    wire receive_beat = in_valid && in_ready;
    wire effective_kill = killed || kill;
    wire keep_is_prefix = in_keep != '0 && (in_keep & (in_keep + 1'b1)) == '0;
    wire valid_input_keep = in_last ? keep_is_prefix : (&in_keep);
    wire capture_beat = receive_beat && valid_input_keep && ingress_size < FRAME_CAPACITY;
    logic [SIZE_BITS-1:0] input_byte_count;
    always @* begin
        input_byte_count = '0;
        for (integer lane = 0; lane < INPUT_BYTES; lane = lane + 1)
            input_byte_count = input_byte_count + SIZE_BITS'(in_keep[lane]);
    end

    wire finish_emit = effective_kill || !session_armed || out_ready;
    wire notional_ready;
    wire decision_commit = state == VALIDATE && notional_ready;
    wire retire_frame = (decision_commit && !admit) || (state == EMIT && finish_emit);
    wire [DATA_WIDTH-1:0] masked_input;
    for (genvar lane = 0; lane < INPUT_BYTES; lane = lane + 1) begin : mask_lane
        assign masked_input[8*lane +: 8] = in_keep[lane] ? in_data[8*lane +: 8] : 8'b0;
    end

    if (DATA_WIDTH != 8 && DATA_WIDTH != 32 && DATA_WIDTH != 64) begin : unsupported_width
        initial $fatal(1, "DATA_WIDTH must be 8, 32, or 64");
    end
    if (NOTIONAL_PIPELINE != 0 && NOTIONAL_PIPELINE != 1) begin : unsupported_pipeline
        initial $fatal(1, "NOTIONAL_PIPELINE must be 0 or 1");
    end
    if (FRAME_SLOTS != 1 && FRAME_SLOTS != 2) begin : unsupported_frame_slots
        initial $fatal(1, "FRAME_SLOTS must be 1 or 2");
    end

    if (NOTIONAL_PIPELINE == 0 && FRAME_SLOTS == 1) begin : single_frame
        logic [SIZE_BITS-1:0] size;
        logic final_auth;
        assign in_ready = rst_n && state == RECEIVE;
        assign frame_size = size;
        assign ingress_size = size;
        assign setup_auth_ok = final_auth;

        always @(posedge clk or negedge rst_n) begin
            if (!rst_n) begin
                state <= RECEIVE;
                size <= '0;
                final_auth <= 1'b0;
            end else begin
                case (state)
                    RECEIVE: if (receive_beat) begin
                        size <= capture_beat ? size + input_byte_count : OVERSIZE;
                        if (in_last) begin
                            final_auth <= in_setup_auth_ok;
                            state <= VALIDATE;
                        end
                    end
                    VALIDATE: begin
                        final_auth <= 1'b0;
                        if (admit)
                            state <= EMIT;
                        else begin
                            size <= '0;
                            state <= RECEIVE;
                        end
                    end
                    EMIT: if (finish_emit) begin
                        size <= '0;
                        state <= RECEIVE;
                    end
                    default: begin
                        size <= '0;
                        final_auth <= 1'b0;
                        state <= RECEIVE;
                    end
                endcase
            end
        end

        wire clear_frame = retire_frame || (state != RECEIVE && state != VALIDATE && state != EMIT);
        for (genvar word = 0; word < MAX_FRAME_BYTES/INPUT_BYTES; word = word + 1) begin : frame_word
            logic [DATA_WIDTH-1:0] data;
            always @(posedge clk or negedge rst_n) begin
                if (!rst_n)
                    data <= '0;
                else if (clear_frame)
                    data <= '0;
                else if (capture_beat && size == SIZE_BITS'(word*INPUT_BYTES))
                    data <= masked_input;
            end
            assign frame_data[DATA_WIDTH*word +: DATA_WIDTH] = data;
        end
    end else begin : frame_queue
        localparam integer BANK_BITS = FRAME_SLOTS == 2 ? 1 : 0;
        logic head, tail;
        logic emit_pending;
        wire [FRAME_SLOTS-1:0] complete;
        wire [FRAME_SLOTS-1:0] final_auth;
        wire [SIZE_BITS-1:0] size [0:FRAME_SLOTS-1];
        wire [511:0] data [0:FRAME_SLOTS-1];

        // The head remains owned by validation/output until it retires. The
        // tail can fill a different bank even while the head is stalled.
        assign in_ready = rst_n && !complete[tail];
        always @* begin
            if (emit_pending)
                state = EMIT;
            else if (complete[head])
                state = VALIDATE;
            else
                state = RECEIVE;
        end
        assign ingress_size = size[tail];
        assign frame_size = size[head];
        assign setup_auth_ok = final_auth[head];
        assign frame_data = data[head];

        always @(posedge clk or negedge rst_n) begin
            if (!rst_n) begin
                head <= 1'b0;
                tail <= 1'b0;
                emit_pending <= 1'b0;
            end else begin
                if (retire_frame) begin
                    head <= head ^ 1'(BANK_BITS);
                    emit_pending <= 1'b0;
                end else if (decision_commit && admit)
                    emit_pending <= 1'b1;
                if (receive_beat && in_last)
                    tail <= tail ^ 1'(BANK_BITS);
            end
        end

        for (genvar bank = 0; bank < FRAME_SLOTS; bank = bank + 1) begin : frame_bank
            logic [SIZE_BITS-1:0] byte_count;
            logic last_auth, has_frame;
            wire receive_here = receive_beat && tail == bank;
            wire capture_here = capture_beat && tail == bank;
            assign size[bank] = byte_count;
            assign final_auth[bank] = last_auth;
            assign complete[bank] = has_frame;

            always @(posedge clk or negedge rst_n) begin
                if (!rst_n) begin
                    byte_count <= '0;
                    last_auth <= 1'b0;
                    has_frame <= 1'b0;
                end else if (retire_frame && head == bank) begin
                    byte_count <= '0;
                    has_frame <= 1'b0;
                end else if (receive_here) begin
                    // Keep one sentinel and drain malformed or oversized frames.
                    byte_count <= capture_here ? byte_count + input_byte_count : OVERSIZE;
                    if (in_last) begin
                        last_auth <= in_setup_auth_ok;
                        has_frame <= 1'b1;
                    end
                end
            end

            for (genvar word = 0; word < MAX_FRAME_BYTES/INPUT_BYTES; word = word + 1) begin : frame_word
                logic [DATA_WIDTH-1:0] payload;
                // Ownership and length determine validity. Ingress overwrites
                // every byte of an admitted frame before it can forward.
                always @(posedge clk) begin
                    if (capture_here && byte_count == SIZE_BITS'(word*INPUT_BYTES))
                        payload <= masked_input;
                end
                assign data[bank][DATA_WIDTH*word +: DATA_WIDTH] = payload;
            end
        end
    end

    // One transfer commits the whole packet. Byte zero is the least
    // significant byte, and out_length gives the number of meaningful bytes.
    assign out_valid = rst_n && state == EMIT && session_armed && !effective_kill;
    localparam logic [511:0] NEW_ORDER_MASK = {512{1'b1}} >> (512 - 8*NEW_ORDER_FRAME_BYTES);
    localparam logic [511:0] CANCEL_MASK = {512{1'b1}} >> (512 - 8*CANCEL_FRAME_BYTES);
    wire [511:0] output_frame = NOTIONAL_PIPELINE == 0 && FRAME_SLOTS == 1 ? frame_data :
                                      frame_data & (is_cancel ? CANCEL_MASK : NEW_ORDER_MASK);
    assign out_data = out_valid ? output_frame : '0;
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
    wire [95:0] notional;
    wire notional_overflow, notional_over_limit;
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

    if (NOTIONAL_PIPELINE == 0) begin : combinational_notional
        assign notional = {64'd0, quantity} * {32'd0, price};
        assign notional_overflow = notional[95:64] != 0;
        assign notional_over_limit = notional[63:0] > policy_max_notional;
        assign notional_ready = 1'b1;
    end else begin : pipelined_notional
        logic [2:0] step;
        logic [31:0] partial [0:3][0:1];
        logic [47:0] row [0:3];
        logic [63:0] half [0:1];
        logic [95:0] product;
        logic overflow;
        wire needs_notional = is_new_order && valid_length && encoding == ENCODING_TYPE &&
                              valid_schema && valid_block;

        assign notional = product;
        assign notional_overflow = overflow;
        assign notional_ready = !needs_notional || step == 3'd5;

        always @(posedge clk or negedge rst_n) begin
            if (!rst_n)
                step <= '0;
            else if (state != VALIDATE || notional_ready)
                step <= '0;
            else
                step <= step + 1'b1;
        end

        // Four price limbs times two quantity limbs. Each limb product fits
        // one 18x18 DSP. The registered sums retain every carry of the full
        // unsigned 64x32 multiplication.
        for (genvar i = 0; i < 4; i = i + 1) begin : price_limb
            for (genvar j = 0; j < 2; j = j + 1) begin : quantity_limb
                always @(posedge clk)
                    partial[i][j] <= price[16*i +: 16] * quantity[16*j +: 16];
            end
            always @(posedge clk)
                row[i] <= {16'b0, partial[i][0]} + {partial[i][1], 16'b0};
        end
        for (genvar i = 0; i < 2; i = i + 1) begin : price_half
            always @(posedge clk)
                half[i] <= {16'b0, row[2*i]} + {row[2*i+1], 16'b0};
        end
        always @(posedge clk) begin
            product <= {32'b0, half[0]} + {half[1], 32'b0};
            overflow <= product[95:64] != 0;
        end

`ifdef BOUNDARY_GATE_RUNTIME_POLICY
        // Runtime policy inputs are live at the decision edge.
        assign notional_over_limit = product[63:0] > policy_max_notional;
`else
        logic over_limit;
        always @(posedge clk)
            over_limit <= product[63:0] > MAX_NOTIONAL;
        assign notional_over_limit = over_limit;
`endif
    end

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
                else if (notional_overflow)
                    reason = REASON_OVERFLOW;
                else if (price == 0 || price < policy_min_price || price > policy_max_price)
                    reason = REASON_PRICE;
                else if (notional_over_limit)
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

            if (decision_commit) begin
                decision_valid <= 1'b1;
                decision_reason <= reason;
                decision_forward <= admit;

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

                // Charge at admission. Kill can revoke a pending delivery
                // after the admission has committed.
                if (admit && is_new_order) begin
                    remembered_count <= remembered_count + 1'b1;
                    accepted_in_window <= window_count + 1'b1;
                end
            end
            if (state != RECEIVE && state != VALIDATE && state != EMIT)
                session_armed <= 1'b0;
        end
    end

    // The logical count masks unused entries, including those from old epochs.
    always @(posedge clk) begin
        if (rst_n && decision_commit && admit && is_new_order)
            remembered_ids[remembered_count] <= order_id;
    end

`ifdef FORMAL
    `include "boundary_gate_properties.svh"
`endif
endmodule

`default_nettype wire
