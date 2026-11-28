#include "auth.hpp"
#include "profile.hpp"

#include <array>
#include <cstddef>
#include <cstdint>

#ifdef _WIN32
#include <windows.h>
#include <bcrypt.h>
#else
#include <openssl/crypto.h>
#include <openssl/evp.h>
#include <openssl/hmac.h>
#endif

namespace reference {

bool verify_setup_mac(const std::uint8_t* frame) {
    static_assert(profile::setup_mac_bytes == 32);
    std::array<std::uint8_t, profile::setup_mac_bytes> mac{};
    const auto* const supplied = frame + profile::setup_mac_offset;

#ifdef _WIN32
    // CNG marks these inputs read-only, although its signature takes PUCHAR.
    const auto status = BCryptHash(BCRYPT_HMAC_SHA256_ALG_HANDLE,
                                   const_cast<PUCHAR>(profile::test_key.data()),
                                   static_cast<ULONG>(profile::test_key.size()),
                                   const_cast<PUCHAR>(frame),
                                   static_cast<ULONG>(profile::setup_mac_offset),
                                   mac.data(), static_cast<ULONG>(mac.size()));
    if (status < 0) {
        return false;
    }

    // Compare every byte of the synthetic setup tag.
    unsigned difference = 0;
    for (std::size_t i = 0; i < mac.size(); ++i) {
        difference |= mac[i] ^ supplied[i];
    }
    return difference == 0;
#else
    unsigned int size = 0;
    return HMAC(EVP_sha256(), profile::test_key.data(),
                static_cast<int>(profile::test_key.size()),
                frame, profile::setup_mac_offset, mac.data(), &size) != nullptr &&
           size == mac.size() &&
           CRYPTO_memcmp(mac.data(), supplied, mac.size()) == 0;
#endif
}

}  // namespace reference
