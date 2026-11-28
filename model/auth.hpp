#pragma once

#include <cstdint>

namespace reference {

// Requires a setup frame whose envelope and exact size have been checked.
bool verify_setup_mac(const std::uint8_t* frame);

}  // namespace reference
