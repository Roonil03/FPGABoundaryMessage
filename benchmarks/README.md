# Host setup verification

The C++ reference authenticates each 54-byte synthetic setup with HMAC-SHA-256. The RTL samples the trusted verdict on that setup's final input handshake. This host measurement times the reference verifier alone, including its tag comparison. It uses the same signed setup for every call, with one successful verification before timing begins.

From the repository root on Linux with OpenSSL development headers installed, run

```sh
mkdir -p build
c++ -std=c++17 -O2 -Igenerated -Imodel benchmarks/setup.cpp model/auth.cpp \
    -lcrypto -o build/setup-verify
cargo run --quiet --locked -- sample >build/setup-sample.bin
build/setup-verify <build/setup-sample.bin >build/setup-host.csv
```

The [recorded batches](setup-host.csv) used GCC 13.3.0 and OpenSSL 3.0.13 under x86-64 WSL2 on an Intel Core i9-11900H. The median of nine batch means was **2.28 µs per verified setup**, with 20,000 successful calls per batch. CPU load, OpenSSL implementation and host hardware affect the result. This cost occurs at setup. The gate-cycle measurements begin at an RTL input handshake and use a simulated receiver.
