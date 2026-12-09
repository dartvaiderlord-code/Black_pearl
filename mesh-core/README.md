# Black Pearl 0.7 — main Rust network core

Canonical Black Pearl transport, no EasyTier or public rendezvous dependency. All new VPN development targets this core; EasyTier 0.6.0 is archived. Not integrated into the Windows GUI or Android VPNService yet. Console diagnostic is not a system VPN and does not route OS packets.

Host creates BPM1 invitation containing room ID, public key and candidate socket addresses. Each client returns its own invitation to host only. Host approves the client, allocates a unique virtual address 10.77.77.x (host .7), and introduces confirmed clients to each other over encrypted pairwise control messages. Clients derive pairwise X25519 keys and send simultaneous UDP probes, validate challenge/response, then exchange encrypted datagrams directly. No user data forwarding by host; no LAN discovery. Optional STUN uses the bound transport socket and an explicitly specified numeric IP:port. No STUN or other external service by default. Public keys must be exchanged through a trusted channel; host is trusted to introduce participants. Do not reuse a session private key across process restarts.

## Console demonstration
Build: `cargo build --release --manifest-path mesh-core/Cargo.toml`.
Run host: `black-pearl-mesh host`, then `save host.txt`.
Run clients: `black-pearl-mesh client host.txt`, then `save a.txt` / `save b.txt`.
Transfer these invitation files via a trusted channel. On host: `accept a.txt` and `accept b.txt`. On each client: `status`, then `send 2 hello` (substitute actual peer octet). No client-to-client manual exchange.
Optional numeric STUN server as final CLI argument. No traffic relay. The IP assigned by protocol is only a logical address at this stage; TUN/WinTun routing not installed. Max 8 guests, 700 bytes per diagnostic datagram. Session-only membership and address allocation, no persistent contacts, no revocation yet. Sequence high-water replay filter may discard reordered datagrams. Host introductions repeat while peers are confirmed; host loss does not immediately tear down already established direct links. Real NAT mapping can change; no guarantee of connectivity across CGNAT. STUN observations may expire before invitations are exchanged; no STUN keepalive at this stage. Security implementation is in development and not independently audited.
Tests verify local host + two clients, direct payload after host shutdown, forged/replayed packet rejection, invitation validation, and STUN parsing on original socket. These are not tests of real NAT.
