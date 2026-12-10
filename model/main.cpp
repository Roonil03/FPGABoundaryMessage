#include "gate.hpp"

#include <array>
#include <cctype>
#include <iostream>
#include <string_view>

namespace {

struct Frame {
    std::array<std::uint8_t, profile::max_frame_bytes> bytes{};
    std::size_t size = 0;
};

enum class Command { invalid, frame, reset, kill, window };

struct Record {
    Command command = Command::invalid;
    Frame frame;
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

bool read_record(std::istream& input, Record& record) {
    // Retain only a command name and the bounded frame, never a whole line/token.
    std::array<char, 6> name{};
    std::size_t name_size = 0;
    unsigned token = 0;
    bool in_token = false;
    bool saw_input = false;
    bool valid = true;
    bool empty_frame = false;
    bool saw_frame = false;
    int high = -1;
    char digit;
    while (input.get(digit)) {
        saw_input = true;
        if (digit == '\n') {
            break;
        }
        if (std::isspace(static_cast<unsigned char>(digit))) {
            in_token = false;
            continue;
        }
        if (!in_token) {
            // Saturate: no amount of extra input can wrap back to a valid token.
            if (token < 3) {
                ++token;
            }
            in_token = true;
        }
        if (token == 1) {
            if (name_size < name.size()) {
                name[name_size++] = digit;
            } else {
                valid = false;
            }
        } else if (token == 2) {
            if (!saw_frame && digit == '-') {
                empty_frame = true;
            } else {
                const int value = hex_digit(digit);
                if (empty_frame || value < 0) {
                    valid = false;
                } else if (high < 0) {
                    high = value;
                } else {
                    auto& frame = record.frame;
                    if (frame.size < frame.bytes.size()) {
                        frame.bytes[frame.size] = static_cast<std::uint8_t>((high << 4) | value);
                    }
                    // max+1 is enough for FRAME_LENGTH, without an unbounded counter.
                    if (frame.size <= frame.bytes.size()) {
                        ++frame.size;
                    }
                    high = -1;
                }
            }
            saw_frame = true;
        } else {
            valid = false;
        }
    }
    if (!saw_input || input.bad() || (!input && !input.eof())) {
        return false;
    }
    const std::string_view command(name.data(), name_size);
    if (valid && command == "FRAME" && token == 2 && high < 0) {
        record.command = Command::frame;
    } else if (valid && token == 1) {
        if (command == "RESET") {
            record.command = Command::reset;
        } else if (command == "KILL") {
            record.command = Command::kill;
        } else if (command == "WINDOW") {
            record.command = Command::window;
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

bool process_record(const Record& record, reference::Gate& gate) {
    reference::Decision decision{profile::Reason::ok};
    switch (record.command) {
        case Command::frame:
            decision = gate.process(record.frame.bytes.data(), record.frame.size);
            break;
        case Command::reset:
            gate.reset();
            break;
        case Command::kill:
            gate.kill();
            break;
        case Command::window:
            gate.advance_window();
            break;
        case Command::invalid:
            return false;
    }
    write_decision(decision, gate.state(), record.frame);
    return true;
}

}  // namespace

int main() {
    reference::Gate gate;
    std::size_t line_number = 0;
    for (;;) {
        Record record;
        if (!read_record(std::cin, record)) {
            break;
        }
        ++line_number;
        if (!process_record(record, gate)) {
            std::cerr << "Invalid command on line " << line_number << '\n';
            return 2;
        }
    }
    return std::cin.eof() && std::cout ? 0 : 1;
}
