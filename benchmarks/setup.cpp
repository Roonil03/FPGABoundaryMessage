// Feed the first length-prefixed record from "boundary-gate sample" on stdin.
#include "auth.hpp"
#include "profile.hpp"

#include <array>
#include <chrono>
#include <cstdint>
#include <iostream>

int main() {
    std::array<std::uint8_t, 4> length{};
    std::array<std::uint8_t, profile::setup_frame_bytes> frame{};
    if (!std::cin.read(reinterpret_cast<char*>(length.data()), length.size())) return 1;
    std::uint32_t frame_bytes = 0;
    for (auto byte : length) frame_bytes = (frame_bytes << 8) | byte;
    if (frame_bytes != frame.size() ||
        !std::cin.read(reinterpret_cast<char*>(frame.data()), frame.size()) ||
        !reference::verify_setup_mac(frame.data())) {
        std::cerr << "Expected a signed synthetic setup record.\n";
        return 1;
    }

    constexpr unsigned trials = 20000;
    std::cout << "batch,verified_setups,elapsed_ns\n";
    for (unsigned batch = 1; batch <= 9; ++batch) {
        unsigned verified = 0;
        const auto start = std::chrono::steady_clock::now();
        for (unsigned i = 0; i < trials; ++i) {
            verified += reference::verify_setup_mac(frame.data());
        }
        const auto elapsed = std::chrono::steady_clock::now() - start;
        if (verified != trials) return 1;
        std::cout << batch << ',' << verified << ','
                  << std::chrono::duration_cast<std::chrono::nanoseconds>(elapsed).count() << '\n';
    }
}
