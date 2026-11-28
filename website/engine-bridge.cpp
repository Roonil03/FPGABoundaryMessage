#include "boundary_gate.cc"
#include "profile.hpp"

#include <array>
#include <cstdint>
#include <initializer_list>
#include <string>
#include <string_view>
#include <utility>

namespace {

using cxxrtl_design::p_boundary__gate;

constexpr std::size_t instrument_slots = BOUNDARY_GATE_INSTRUMENT_SLOTS;
constexpr std::size_t id_storage_capacity = BOUNDARY_GATE_ID_STORAGE_CAPACITY;
constexpr std::size_t max_raw_bytes = 65536;
constexpr std::uint32_t max_stall_cycles = 10000;
static_assert(profile::allowed_instruments.size() <= instrument_slots);
static_assert(profile::order_id_capacity <= id_storage_capacity);

p_boundary__gate gate;
std::array<std::uint16_t, instrument_slots> instruments;
std::array<std::uint8_t, max_raw_bytes> input;
std::array<std::uint8_t, profile::max_frame_bytes> output;
std::array<std::uint32_t, 6> state;

struct Transaction {
    std::uint32_t reason;
    std::uint32_t length;
    std::uint32_t input;
    std::uint32_t decision;
    std::uint32_t stall;
    std::uint32_t output;
    std::uint32_t total;
};
Transaction transaction;
static_assert(sizeof(Transaction) == 7 * sizeof(std::uint32_t));

void tick() {
    gate.p_clk.set(true);
    gate.step();
    gate.p_clk.set(false);
    gate.step();
}

void clear_input() {
    gate.p_in__valid.set(false);
    gate.p_in__last.set(false);
    gate.p_in__setup__auth__ok.set(false);
}

std::uint8_t output_byte(std::size_t index) {
    const auto& data = gate.p_out__data.data;
    constexpr auto bytes_per_chunk = sizeof(data[0]);
    return static_cast<std::uint8_t>(
        data[index / bytes_per_chunk] >> (8 * (index % bytes_per_chunk)));
}

using NumberFields = std::initializer_list<std::pair<std::string_view, std::uint64_t>>;

void append_numbers(std::string& json, NumberFields fields) {
    for (const auto& [name, value] : fields) {
        json += '"';
        json += name;
        json += "\":";
        json += std::to_string(value);
        json += ',';
    }
}

void append_template(std::string& json, std::string_view name, std::size_t index, NumberFields extra) {
    const auto& layout = profile::templates[index];
    json += ",\"";
    json += name;
    json += "\":{";
    append_numbers(json, {
        {"id", layout.id}, {"blockLength", layout.block_length}, {"bytes", layout.frame_bytes},
        {"epochOffset", profile::epoch_offset}, {"sequenceOffset", profile::sequence_offset},
    });
    append_numbers(json, extra);
    json.back() = '}';
}

std::string describe() {
    std::string json = "{\"wire\":{";
    append_numbers(json, {
        {"lengthOffset", profile::message_length_offset}, {"encodingOffset", profile::encoding_type_offset},
        {"blockLengthOffset", profile::block_length_offset}, {"templateIdOffset", profile::template_id_offset},
        {"schemaIdOffset", profile::schema_id_offset}, {"versionOffset", profile::version_offset},
        {"encoding", profile::encoding_type}, {"schemaId", profile::schema_id}, {"version", profile::schema_version},
        {"buy", profile::side_buy}, {"sell", profile::side_sell},
    });
    json += "\"testKey\":[";
    for (const auto byte : profile::test_key) {
        json += std::to_string(byte);
        json += ',';
    }
    json.back() = ']';
    append_template(json, "setup", 0, {{"macOffset", profile::setup_mac_offset}});
    append_template(json, "newOrder", 1, {
        {"orderIdOffset", profile::new_order_order_id_offset}, {"instrumentOffset", profile::new_order_instrument_offset},
        {"sideOffset", profile::new_order_side_offset}, {"quantityOffset", profile::new_order_quantity_offset},
        {"priceOffset", profile::new_order_price_offset},
    });
    append_template(json, "cancel", 2, {{"orderIdOffset", profile::cancel_order_id_offset}});
    append_template(json, "heartbeat", 3, {});
    json += "},\"policy\":{";
    append_numbers(json, {
        {"max_quantity", profile::max_quantity}, {"max_orders_per_window", profile::max_orders_per_window},
        {"order_id_capacity", profile::order_id_capacity},
    });
    json += "\"min_price\":\"" + std::to_string(profile::min_price) + "\",";
    json += "\"max_price\":\"" + std::to_string(profile::max_price) + "\",";
    json += "\"max_notional\":\"" + std::to_string(profile::max_notional) + "\",";
    json += "\"allowed_instruments\":[";
    for (const auto instrument : profile::allowed_instruments) {
        json += std::to_string(instrument);
        json += ',';
    }
    json.back() = ']';
    json += "},\"bounds\":{";
    append_numbers(json, {
        {"maxInstruments", instrument_slots}, {"maxOrderIdCapacity", id_storage_capacity},
        {"maxRawFrameBytes", max_raw_bytes}, {"maxStallCycles", max_stall_cycles},
    });
    json.back() = '}';
    json += '}';
    return json;
}

}  // namespace

extern "C" {

const char* gate_describe() {
    static const auto description = describe();
    return description.c_str();
}

const char* gate_reason_name(std::uint32_t reason) {
    return profile::reason_name(static_cast<profile::Reason>(reason)).data();
}

const std::uint32_t* gate_state() {
    state = {
        gate.p_session__armed.get<std::uint32_t>(), gate.p_session__epoch.get<std::uint32_t>(),
        gate.p_expected__sequence.get<std::uint32_t>(), gate.p_killed.get<std::uint32_t>(),
        gate.p_accepted__in__window.get<std::uint32_t>(), gate.p_remembered__count.get<std::uint32_t>(),
    };
    return state.data();
}

void gate_reset() {
    clear_input();
    gate.p_kill.set(false);
    gate.p_rate__tick.set(false);
    gate.p_out__ready.set(false);
    gate.p_rst__n.set(false);
    tick();
    gate.p_rst__n.set(true);
    gate.step();
}

void gate_kill() {
    gate.p_kill.set(true);
    tick();
    gate.p_kill.set(false);
    gate.step();
}

void gate_window_tick() {
    gate.p_rate__tick.set(true);
    tick();
    gate.p_rate__tick.set(false);
    gate.step();
}

std::uint16_t* gate_policy_instruments() {
    return instruments.data();
}

void gate_apply_policy(std::uint32_t max_quantity, std::uint64_t min_price, std::uint64_t max_price,
                       std::uint64_t max_notional, std::uint16_t max_orders_per_window,
                       std::uint16_t order_id_capacity) {
    gate.p_policy__max__quantity.set(max_quantity);
    gate.p_policy__min__price.set(min_price);
    gate.p_policy__max__price.set(max_price);
    gate.p_policy__max__notional.set(max_notional);
    gate.p_policy__max__orders__per__window.set(max_orders_per_window);
    gate.p_policy__order__id__capacity.set(order_id_capacity);
    auto& slots = gate.p_policy__instruments;
    slots = {};
    constexpr auto slots_per_chunk = sizeof(slots.data[0]) / sizeof(instruments[0]);
    for (std::size_t i = 0; i < instruments.size(); ++i)
        slots.data[i / slots_per_chunk] |= std::uint32_t{instruments[i]} << (16 * (i % slots_per_chunk));
    gate_reset();
}

std::uint8_t* gate_input() {
    return input.data();
}

const std::uint8_t* gate_output() {
    return output.data();
}

const Transaction* gate_process(std::uint32_t length, bool setup_auth_ok, std::uint32_t stall_cycles) {
    if (!length || length > input.size() || stall_cycles > max_stall_cycles)
        return nullptr;

    transaction = {};
    for (std::size_t i = 0; i < length; ++i) {
        if (!gate.p_in__ready.get<bool>())
            return nullptr;
        const bool last = i + 1 == length;
        gate.p_in__data.set(input[i]);
        gate.p_in__valid.set(true);
        gate.p_in__last.set(last);
        gate.p_in__setup__auth__ok.set(last && setup_auth_ok);
        tick();
        ++transaction.input;
        ++transaction.total;
    }
    clear_input();

    do {
        tick();
        ++transaction.decision;
        ++transaction.total;
    } while (!gate.p_decision__valid.get<bool>() && transaction.decision < 64);
    if (!gate.p_decision__valid.get<bool>())
        return nullptr;
    transaction.reason = gate.p_decision__reason.get<std::uint32_t>();
    if (!gate.p_decision__forward.get<bool>()) {
        return gate.p_out__valid.get<bool>() ? nullptr : &transaction;
    }

    for (std::uint32_t i = 0; i < stall_cycles; ++i) {
        if (!gate.p_out__valid.get<bool>())
            return nullptr;
        tick();
        ++transaction.stall;
        ++transaction.total;
    }

    gate.p_out__ready.set(true);
    gate.step();
    const auto packet_length = gate.p_out__length.get<std::uint32_t>();
    if (!gate.p_out__valid.get<bool>() || !packet_length || packet_length > output.size())
        return nullptr;
    for (std::size_t i = 0; i < packet_length; ++i)
        output[i] = output_byte(i);
    tick();
    transaction.length = packet_length;
    ++transaction.output;
    ++transaction.total;
    gate.p_out__ready.set(false);
    gate.step();
    return &transaction;
}

}  // extern "C"
