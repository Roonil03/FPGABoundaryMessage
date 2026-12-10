#include "gate.hpp"

#include <array>
#include <charconv>
#include <chrono>
#include <cstdio>
#include <iostream>
#include <string_view>
#ifdef _WIN32
#include <fcntl.h>
#include <io.h>
#else
#include <signal.h>
#endif

namespace {
#ifndef _WIN32
volatile sig_atomic_t requested_kill = 0;
void latch_kill(int) { requested_kill = 1; }
#endif

struct Options {
    bool audit = false;
    unsigned window_ms = 1000;
};

bool parse_options(int argc, char** argv, Options& options) {
    for (int i = 1; i < argc; ++i) {
        const std::string_view arg = argv[i];
        if (arg == "--audit") {
            options.audit = true;
        } else if (arg == "--window-ms" && i + 1 < argc) {
            const std::string_view value = argv[++i];
            const auto end = value.data() + value.size();
            const auto result = std::from_chars(value.data(), end, options.window_ms);
            if (result.ec != std::errc{} || result.ptr != end || options.window_ms == 0)
                return false;
        } else {
            return false;
        }
    }
    return true;
}

int output_failure() {
    std::cerr << "Standard output write or flush failed\n";
    return 1;
}

int filter(const Options& options) {
    using clock = std::chrono::steady_clock;
    const auto start = clock::now();
    const std::chrono::milliseconds window(options.window_ms);
    decltype((start - start) / window) previous_window = 0;
    reference::Gate gate;
    std::array<std::uint8_t, profile::max_frame_bytes> frame{};
    std::uint64_t record_number = 0;
    for (;;) {
        std::array<unsigned char, 4> prefix{};
        if (!std::cin.read(reinterpret_cast<char*>(prefix.data()), prefix.size())) {
            if (std::cin.eof() && !std::cin.bad() && std::cin.gcount() == 0) return 0;
            std::cerr << "Incomplete record length or input failure\n";
            return 2;
        }
        std::uint32_t length = 0;
        for (auto byte : prefix) length = (length << 8) | byte;
        if (length > frame.size()) {
            std::cerr << "Record exceeds the input bound; stream stopped\n";
            return 2;
        }
        if (!std::cin.read(reinterpret_cast<char*>(frame.data()), length)) {
            std::cerr << "Incomplete record body or input failure\n";
            return 2;
        }

        const auto current_window = (clock::now() - start) / window;
        if (current_window != previous_window) {
            gate.advance_window();
            previous_window = current_window;
        }
#ifndef _WIN32
        if (requested_kill) gate.kill();
#endif
        const auto decision = gate.process(frame.data(), length);
        ++record_number;
        if (decision.forward) {
            std::cout.write(reinterpret_cast<const char*>(frame.data()), length).flush();
            if (!std::cout) return output_failure();
        }
        if (options.audit || (decision.reason != profile::Reason::ok &&
                              decision.reason != profile::Reason::setup_accepted &&
                              decision.reason != profile::Reason::recovered)) {
            std::cerr << record_number << ' ' << profile::reason_name(decision.reason) << ' '
                      << (decision.forward ? length : 0) << '\n';
        }
    }
}
} // namespace

int main(int argc, char** argv) {
#ifndef _WIN32
    struct sigaction action{};
    sigemptyset(&action.sa_mask);
    action.sa_handler = SIG_IGN;
    if (sigaction(SIGPIPE, &action, nullptr) != 0) {
        std::perror("Could not ignore SIGPIPE");
        return 1;
    }
#endif
    constexpr auto usage = "gate-filter [--audit] [--window-ms N]\n"
        "Read u32 big-endian length + frame records from stdin. Write admitted SOFH frames to stdout.\n";
    if (argc == 2 && std::string_view(argv[1]) == "--help") {
        std::cout << usage << std::flush;
        return std::cout ? 0 : output_failure();
    }
    Options options;
    if (!parse_options(argc, argv, options)) {
        std::cerr << usage;
        return 2;
    }
#ifdef _WIN32
    if (_setmode(_fileno(stdin), _O_BINARY) == -1 ||
        _setmode(_fileno(stdout), _O_BINARY) == -1) {
        std::perror("Could not set binary input and output mode");
        return 1;
    }
#else
    action.sa_handler = latch_kill;
    action.sa_flags = SA_RESTART;
    if (sigaction(SIGUSR1, &action, nullptr) != 0) {
        std::perror("Could not install SIGUSR1 handler");
        return 1;
    }
#endif
    std::ios::sync_with_stdio(false);
    std::cin.tie(nullptr);
    return filter(options);
}
