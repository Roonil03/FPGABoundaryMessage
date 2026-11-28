#include "gate.hpp"

#include <array>
#include <iostream>
#include <sstream>
#include <string>

namespace {

struct Frame {
    std::array<std::uint8_t, profile::max_frame_bytes> bytes{};
    std::size_t size = 0;
};

int hex_digit(char digit) {
    if (digit >= '0' && digit <= '9') {
        return digit - '0';
    }
    if (digit >= 'a' && digit <= 'f') {
        return digit - 'a' + 10;
    }
    if (digit >= 'A' && digit <= 'F') {
        return digit - 'A' + 10;
    }
    return -1;
}

bool read_frame(const std::string& hex, Frame& frame) {
    if (hex == "-") {
        return true;
    }
    if (hex.size() % 2 != 0) {
        return false;
    }
    frame.size = hex.size() / 2;
    for (std::size_t i = 0; i < frame.size; ++i) {
        const int high = hex_digit(hex[2 * i]);
        const int low = hex_digit(hex[2 * i + 1]);
        if (high < 0 || low < 0) {
            return false;
        }
        // Keep the supplied size for the length check even after storage is full.
        if (i < frame.bytes.size()) {
            frame.bytes[i] = static_cast<std::uint8_t>((high << 4) | low);
        }
    }
    return true;
}

void write_decision(reference::Decision decision, const reference::State& state, const Frame& frame) {
    std::cout << static_cast<unsigned>(decision.reason)
              << ' ' << state.armed << ' ' << state.killed << ' ' << state.epoch
              << ' ' << state.expected << ' ' << state.used_ids << ' ' << state.rate_count << ' ';
    if (decision.forward) {
        constexpr char digits[] = "0123456789abcdef";
        for (std::size_t i = 0; i < frame.size; ++i) {
            const auto byte = frame.bytes[i];
            std::cout << digits[byte >> 4] << digits[byte & 0x0f];
        }
    } else {
        std::cout << '-';
    }
    std::cout << '\n';
}

bool process_line(const std::string& line, reference::Gate& gate) {
    std::istringstream input(line);
    std::string command;
    std::string hex;
    std::string extra;
    input >> command;

    Frame frame;
    reference::Decision decision{profile::Reason::ok};
    if (command == "FRAME") {
        if (!(input >> hex) || (input >> extra) || !read_frame(hex, frame)) {
            return false;
        }
        decision = gate.process(frame.bytes.data(), frame.size);
    } else {
        if (input >> extra) {
            return false;
        }
        if (command == "RESET") {
            gate.reset();
        } else if (command == "KILL") {
            gate.kill();
        } else if (command == "WINDOW") {
            gate.advance_window();
        } else {
            return false;
        }
    }
    write_decision(decision, gate.state(), frame);
    return true;
}

}  // namespace

int main() {
    reference::Gate gate;
    std::string line;
    std::size_t line_number = 0;
    while (std::getline(std::cin, line)) {
        ++line_number;
        if (!process_line(line, gate)) {
            std::cerr << "Invalid command on line " << line_number << '\n';
            return 2;
        }
    }
    return std::cin.eof() && std::cout ? 0 : 1;
}
