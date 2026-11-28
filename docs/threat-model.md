# Threat model

The experiment protects a simulated downstream order receiver from invalid complete frames and partial delivery. The sender controls the bytes, declared length, epoch, sequence, order IDs, and requested orders. A stalled receiver can hold an accepted packet pending. The gate must still respond to kill and reset.

The experiment trusts the clock, reset, kill input, rate-window source, generated policy, simulation host, and the adapter that supplies the true frame boundary and setup verification result. The HMAC covers the setup header and session fields. The public test key is included so anyone can reproduce the vectors. Application frames carry no MAC. An authenticated session is only meaningful if its traffic and setup verdict remain bound to the same trusted transport.

The epoch high-water mark and remembered IDs live in volatile state. Hard reset permits a previous signed setup to be replayed. A higher-epoch setup with a bad tag can close a session. An unterminated frame occupies the only buffer until its final beat arrives or reset occurs. A blocked receiver occupies the buffer until it accepts the pending frame, kill revokes it, or reset occurs. These are availability and freshness limits of this simulation.

Cancel validates that a new order with the referenced ID was admitted in this epoch. It does not establish whether that order is still open. The gate does not track fills, positions, aggregate exposure, or broker acknowledgments. The sticky kill blocks cancels as well as new orders.

The demonstration uses synthetic frames and has no broker, exchange, TLS, or board interface. Simulated cycle counts exclude transport and software authentication time. FPGA resource use, clock frequency, physical faults, side channels, production security, venue compatibility, and regulatory compliance have not been evaluated.
