#include "gate.hpp"
#include "auth.hpp"

#include <algorithm>
#include <limits>

namespace reference {
namespace {

using profile::Reason;

template <typename UInt>
UInt read_little_endian(const std::uint8_t* field) {
    std::uint64_t value = 0;
    for (std::size_t i = 0; i < sizeof(UInt); ++i) {
        value |= std::uint64_t{field[i]} << (8 * i);
    }
    return static_cast<UInt>(value);
}

std::uint16_t read_big_endian_16(const std::uint8_t* field) {
    return static_cast<std::uint16_t>((std::uint16_t{field[0]} << 8) | field[1]);
}

std::uint32_t read_big_endian_32(const std::uint8_t* field) {
    return (std::uint32_t{field[0]} << 24) | (std::uint32_t{field[1]} << 16) |
           (std::uint32_t{field[2]} << 8) | field[3];
}

}  // namespace

void Gate::reset() {
    *this = Gate{};
}

void Gate::kill() {
    state_.killed = true;
}

void Gate::advance_window() {
    state_.rate_count = 0;
}

const State& Gate::state() const {
    return state_;
}

Decision Gate::process(const std::uint8_t* frame, std::size_t size) {
    if (size < profile::min_frame_bytes || size > profile::max_frame_bytes ||
        read_big_endian_32(frame + profile::message_length_offset) != size) {
        return {Reason::frame_length};
    }
    if (read_big_endian_16(frame + profile::encoding_type_offset) != profile::encoding_type) {
        return {Reason::encoding};
    }
    if (read_little_endian<std::uint16_t>(frame + profile::schema_id_offset) != profile::schema_id ||
        read_little_endian<std::uint16_t>(frame + profile::version_offset) != profile::schema_version) {
        return {Reason::schema};
    }

    const auto type = read_little_endian<std::uint16_t>(frame + profile::template_id_offset);
    const auto descriptor = std::find_if(profile::templates.begin(), profile::templates.end(),
        [type](const auto& item) { return item.id == type; });
    if (descriptor == profile::templates.end()) {
        return {Reason::template_};
    }
    if (size != descriptor->frame_bytes ||
        read_little_endian<std::uint16_t>(frame + profile::block_length_offset) != descriptor->block_length) {
        return {Reason::block_length};
    }

    const auto epoch = read_little_endian<std::uint32_t>(frame + profile::epoch_offset);
    const auto sequence = read_little_endian<std::uint32_t>(frame + profile::sequence_offset);
    if (type == profile::setup_template_id) {
        return setup(frame, epoch, sequence);
    }
    if (!state_.armed) {
        return {Reason::unarmed};
    }
    if (epoch != state_.epoch) {
        return {Reason::epoch};
    }
    if (sequence < state_.expected) {
        if (sequence != 0 && sequence == state_.expected - 1) {
            return {Reason::duplicate_seq};
        }
        return {Reason::stale_seq};
    }
    if (sequence > state_.expected) {
        state_.armed = false;
        return {Reason::gap};
    }
    if (sequence == std::numeric_limits<std::uint32_t>::max()) {
        state_.armed = false;
        return {Reason::seq_exhausted};
    }
    ++state_.expected;

    if (type == profile::heartbeat_template_id) {
        return {Reason::ok};
    }
    if (state_.killed) {
        return {Reason::killed};
    }
    return application(frame, type);
}

Decision Gate::setup(const std::uint8_t* frame, std::uint32_t epoch, std::uint32_t sequence) {
    if (sequence != 0) {
        return {Reason::setup_seq};
    }
    if (epoch <= state_.epoch) {
        return {Reason::epoch};
    }
    if (!verify_setup_mac(frame)) {
        state_.armed = false;
        return {Reason::auth};
    }

    const auto reason = state_.epoch == 0 ? Reason::setup_accepted : Reason::recovered;
    state_.armed = true;
    state_.epoch = epoch;
    state_.expected = 1;
    state_.used_ids = 0;
    state_.rate_count = 0;
    return {reason};
}

Decision Gate::application(const std::uint8_t* frame, std::uint16_t type) {
    const bool is_new = type == profile::new_order_template_id;
    const auto id_offset = is_new ? profile::new_order_order_id_offset : profile::cancel_order_id_offset;
    const auto order_id = read_little_endian<std::uint32_t>(frame + id_offset);
    if (order_id == 0) {
        return {Reason::field};
    }
    if (is_new) {
        const auto side = frame[profile::new_order_side_offset];
        if (side != profile::side_buy && side != profile::side_sell) {
            return {Reason::field};
        }
    }

    const auto end = order_ids_.begin() + state_.used_ids;
    const bool known = std::find(order_ids_.begin(), end, order_id) != end;
    if (!is_new) {
        return known ? Decision{Reason::ok, true} : Decision{Reason::unknown_id};
    }
    if (known) {
        return {Reason::duplicate_id};
    }
    return new_order(frame, order_id);
}

Decision Gate::new_order(const std::uint8_t* frame, std::uint32_t order_id) {
    const auto instrument = read_little_endian<std::uint16_t>(frame + profile::new_order_instrument_offset);
    const auto& allowed = profile::allowed_instruments;
    if (std::find(allowed.begin(), allowed.end(), instrument) == allowed.end()) {
        return {Reason::instrument};
    }
    const auto quantity = read_little_endian<std::uint32_t>(frame + profile::new_order_quantity_offset);
    if (quantity == 0 || quantity > profile::max_quantity) {
        return {Reason::quantity};
    }
    const auto price = read_little_endian<std::uint64_t>(frame + profile::new_order_price_offset);
    if (price > std::numeric_limits<std::uint64_t>::max() / quantity) {
        return {Reason::overflow};
    }
    if (price == 0 || price < profile::min_price || price > profile::max_price) {
        return {Reason::price};
    }
    if (price * quantity > profile::max_notional) {
        return {Reason::notional};
    }
    if (state_.rate_count >= profile::max_orders_per_window) {
        return {Reason::rate};
    }
    if (state_.used_ids == order_ids_.size()) {
        return {Reason::capacity};
    }

    order_ids_[state_.used_ids] = order_id;
    ++state_.used_ids;
    ++state_.rate_count;
    return {Reason::ok, true};
}

}  // namespace reference
