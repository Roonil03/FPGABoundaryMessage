#pragma once

#include "profile.hpp"

#include <array>
#include <cstddef>
#include <cstdint>

namespace reference {

struct State {
    bool armed = false;
    bool killed = false;
    std::uint32_t epoch = 0;
    std::uint32_t expected = 0;
    std::size_t used_ids = 0;
    std::uint32_t rate_count = 0;
};

struct Decision {
    profile::Reason reason;
    bool forward = false;
};

class Gate {
public:
    void reset();
    void kill();
    void advance_window();
    const State& state() const;

    // A forward decision applies to these exact bytes.
    Decision process(const std::uint8_t* frame, std::size_t size);

private:
    Decision setup(const std::uint8_t* frame, std::uint32_t epoch, std::uint32_t sequence);
    Decision application(const std::uint8_t* frame, std::uint16_t type);
    Decision new_order(const std::uint8_t* frame, std::uint32_t order_id);

    State state_{};
    std::array<std::uint32_t, profile::order_id_capacity> order_ids_{};
};

}  // namespace reference
