# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.25.0] - 2026-12-28

0.25.0 adds the block checks of OCaml Mina 4.0.6, and fixes how a node finds its
first peers. Upgrade every node, block producers first. See [the release
notes](docs/release/0.25.0.md).

### OCaml node

- **Consensus**: the node refuses a block whose body isn't the one its header
  names, whose timestamp doesn't fit in 63 bits, that holds an ill-formed user
  command, or whose coinbase or fee transfer was not applied. It makes these
  checks wherever the block comes from, as OCaml 4.0.6 does. The root block of a
  chain may hold a failed coinbase or fee transfer, but they must add up
  ([#87](https://github.com/minanode/mina-rust/pull/87))
- **zkApps**: the pool and blocks refuse a zkApp command that sets an account's
  timing, or whose top-level account update uses the token of a parent
  ([#87](https://github.com/minanode/mina-rust/pull/87))
- **Ledger**: the node refuses a block with more SNARK work than jobs, more
  transactions than fit, or a wrong number of statuses. Three rare transactions
  get the same status as in OCaml
  ([#87](https://github.com/minanode/mina-rust/pull/87))
- **Sync**: a scan state from a peer must have the network's constants and its
  jobs in order, and the proof of a best tip must lead from its root to the tip
  ([#87](https://github.com/minanode/mina-rust/pull/87))

### Changed

- **Block producer**: blocks propose protocol version 4.0.6 by default, as OCaml
  4.0.6 does ([#87](https://github.com/minanode/mina-rust/pull/87))
- **Node**: a node started without `--peers`, a peer list or `--seed` downloads
  its network's list of seeds, as the OCaml node does. It dials those seeds and
  the built-in ones. After 5 seconds without the list, it dials the built-in
  ones alone. A genesis config can name another list, as `daemon.peer_list_url`
  ([#85](https://github.com/minanode/mina-rust/pull/85))

### Fixed

- **Block producer**: the node no longer loses a slot to a block that it can't
  make or then refuses, in several rare cases. If the coinbase or a fee transfer
  would still fail, it makes an empty block
  ([#87](https://github.com/minanode/mina-rust/pull/87))
- **Block producer**: a slot that another node with the same key won with the
  same block shows as "Matching block in chain", not as lost
  ([#86](https://github.com/minanode/mina-rust/pull/86))
- **Block producer**: the node saves the confirmation count at 15 blocks too, so
  a confirmed block no longer shows as pending after an outage. A block that the
  node can't follow any more, and whose last saved count is below 15, shows as
  "Last seen in chain" ([#86](https://github.com/minanode/mina-rust/pull/86))
- **Block producer**: a block of the node's own that enters the chain with
  another on top counts as produced. One that another block replaces shows as
  orphaned at once ([#86](https://github.com/minanode/mina-rust/pull/86))
- **Node**: a refused block no longer hides the best chain without it, and a
  block with a changed proof, body or protocol version no longer makes the node
  refuse the unchanged block with the same hash
  ([#87](https://github.com/minanode/mina-rust/pull/87))
- **Node**: a peer whose name doesn't resolve at startup is looked up again
  until it does. Before, a node that started without a network had no peers
  until a restart ([#85](https://github.com/minanode/mina-rust/pull/85))
- **Node**: the built-in mainnet seeds are those of the official list again. Six
  had changed their peer IDs, so a new node found few peers
  ([#85](https://github.com/minanode/mina-rust/pull/85))
- **Node**: the node skips a malformed address in a peer list and starts
  ([#85](https://github.com/minanode/mina-rust/pull/85))

## [0.24.1] - 2026-12-15

0.24.1 fixes the count of blocks on top that a block producer shows for its own
blocks after a restart. See [the release notes](docs/release/0.24.1.md).

### Fixed

- **Block producer**: the node now saves the verified confirmation count at
  depth `k`, even when it catches up several blocks at once. The dashboard
  adds “when last seen” to counts it can no longer verify
  ([#75](https://github.com/minanode/mina-rust/pull/75))
- **Development Tools**: the `verifier_index_cache` example waits for the
  verifier index files, which the node writes in the background since 0.24.0
  ([#82](https://github.com/minanode/mina-rust/pull/82))

## [0.24.0] - 2026-12-15

0.24.0 syncs a new node faster, native and in the browser. The web node asks for
1 GiB of memory at the start, to make a crash during a sync less likely. The
faster sync makes the same checks on ledgers and proofs as before. See [the
release notes](docs/release/0.24.0.md).

### Added

- **CLI**: `mina node --sync-requests-per-peer N`, or
  `MINA_SYNC_REQUESTS_PER_PEER`, sets how many ledger requests a syncing node
  keeps open with each libp2p peer, 1 to 40. The default is 16 for OCaml peers
  and at most 4 for others. At 1 the node asks each peer for one thing at a time
  ([#76](https://github.com/minanode/mina-rust/pull/76))
- **API**: each peer in `/state/peers` and the operator `/status` has
  `agent_version`, the agent version from its libp2p Identify message, cut to
  128 bytes ([#74](https://github.com/minanode/mina-rust/pull/74))
- **CLI**: `mina node --proposed-protocol-version NN.NN.NN`, or
  `MINA_PROPOSED_PROTOCOL_VERSION`, sets the version that produced blocks
  propose in place of the built-in 4.0.1, as OCaml 4.0.5's flag does. The node
  refuses at startup a version that peers reject or an archive cannot store
  ([#73](https://github.com/minanode/mina-rust/pull/73))
- **GraphQL**: `Block` has `currentProtocolVersion` and
  `proposedProtocolVersion`, with OCaml 4.0.5's `ProtocolVersion` type
  ([#73](https://github.com/minanode/mina-rust/pull/73))

### Changed

- **Web node**: a new browser node syncs in about half the time on a fast
  connection. It connects sooner, fetches the staged ledger and blocks while the
  ledgers sync, and checks the last blocks' proofs early
  ([#77](https://github.com/minanode/mina-rust/pull/77))
- **Node**: a new node syncs mainnet from the network in a quarter of the time or
  less on a fast connection. It asks each OCaml peer for up to 16 ledger parts
  at once, fetches the staged ledger and the next blocks early, and hashes
  ledgers faster. The checks on ledgers and proofs are the same
  ([#76](https://github.com/minanode/mina-rust/pull/76),
  [#79](https://github.com/minanode/mina-rust/pull/79))
- **Node**: a native node's shared thread pool uses every CPU. It left one free
  before. A node that catches up on several blocks checks the last blocks'
  proofs early ([#76](https://github.com/minanode/mina-rust/pull/76),
  [#77](https://github.com/minanode/mina-rust/pull/77))
- **P2P**: for two minutes after its first peer lookup, a node short of peers
  starts another 5 s after the last one ends, whatever
  `KADEMLIA_BOOTSTRAP_TIMEOUT` and `KADEMLIA_INITIAL_BOOTSTRAP_TIMEOUT` say. It
  may dial up to 8 new peers at a time
  ([#76](https://github.com/minanode/mina-rust/pull/76))
- **P2P**: the node sends `mina-rust/<version>` as its libp2p identify agent
  version, in place of `mina`, so a peer can tell which client and release it
  talks to ([#73](https://github.com/minanode/mina-rust/pull/73))
- **Node**: header prevalidation applies OCaml's `Protocol_version.is_valid` to
  the current and any proposed version, as OCaml's
  `Header.protocol_version_status` does
  ([#73](https://github.com/minanode/mina-rust/pull/73))

### Fixed

- **Web node**: a sync could stop with "memory access out of bounds" when the
  node's memory grew while its threads ran, probably because of a race in
  Chrome. The node now asks for 1 GiB before it starts them
  ([#78](https://github.com/minanode/mina-rust/pull/78))
- **API**: `/stats/sync/progress` gives the stage `Idle`, and each ledger as
  `waiting`, until a node's first sync starts. It gave `Synced` and `done`
  ([#77](https://github.com/minanode/mina-rust/pull/77))

## [0.23.1] - 2026-12-01

0.23.1 fixes a bug that stopped a long-running node from adding gossiped
transactions to its pool, and uptime reports with zkApp work that the delegation
verifier rejected. Produced blocks propose protocol version 4.0.1. See
[the release notes](docs/release/0.23.1.md).

### Changed

- **Block producer**: produced blocks propose protocol version 4.0.1, as OCaml's
  do after 4.0.4. It counts the producers that check the whole protocol state of
  the blocks they apply, which this node has done since 0.20.1. The native and
  the web node's producers propose it, and it activates nothing
  ([#70](https://github.com/minanode/mina-rust/pull/70))

### Fixed

- **Node**: a long-running node could stop adding gossiped transactions to its
  pool, and a block producer then made empty blocks. The candidate queue now
  verifies each pubsub message whole, from its own commands in wire and arrival
  order, so no message is left with nothing to verify ahead of later ones
  ([#68](https://github.com/minanode/mina-rust/pull/68))
- **Node**: transaction gossip forwards only the message it verified. A gossip
  message's attached signing key must be its publisher's, each cached message is
  named by a digest of its bytes, and a second message under a cached publisher
  and sequence number is ignored
  ([#68](https://github.com/minanode/mina-rust/pull/68))
- **Uptime**: a report's SNARK work for a zkApp command binds the submitter and
  fee. 0.20.1 to 0.23.0 left that digest at zero, as
  OCaml 4.0.3 and 4.0.4 do, and the delegation verifier rejects such a report.
  The release gate no longer accepts it either
  ([#69](https://github.com/minanode/mina-rust/pull/69))

## [0.23.0] - 2026-11-20

0.23.0 lets a Rust node serve staged-ledger answers of up to 192 MiB, so it can
serve a devnet bootstrap. It cuts memory in the transaction pool and in block
apply, and adds `--no-serve-retired-staged-ledgers` for nodes that serve no
bootstrapping peers. The dashboard gets an Archive page. `POST /archive/resend`
now needs a header and a JSON body. See
[the release notes](docs/release/0.23.0.md).

### Added

- **Node**: `--no-serve-retired-staged-ledgers`
  (`MINA_NO_SERVE_RETIRED_STAGED_LEDGERS`) keeps no scan states for retired
  roots on a node that serves no bootstrapping peers. Such a node answers a
  request for a retired root as for an unknown block. The web node does this by
  default, while it dials only its seed relays and sharing is off
  ([#63](https://github.com/minanode/mina-rust/pull/63))
- **Dashboard**: an Archive page for a node that feeds an archive process. It
  shows whether the feed is up to date, replays one or every retained block, and
  checks the archive's database through the archive's metrics
  (`MINA_ARCHIVE_METRICS_ADDRESS`)
  ([#64](https://github.com/minanode/mina-rust/pull/64))

### Changed

- **Node**: the transaction pool keeps one copy of each command instead of one
  per index. In a pool of 120 zkApp commands with 15 proofs each, one per
  sender, a command takes 321 KiB instead of 727 KiB with proofs in memory
  ([#61](https://github.com/minanode/mina-rust/pull/61))
- **Node**: read the latest ledger proof without cloning the transactions of the
  tree that emitted it. Applying or producing a block whose emitted tree holds
  121 zkApp commands with 15 proofs each no longer copies 32.4 MiB.
  `DiffResult::ledger_proof` is now `Option<LedgerProof>`
  ([#62](https://github.com/minanode/mina-rust/pull/62))
- **Node**: `POST /archive/resend` needs the `x-mina-archive-control` header and
  a JSON body, and refuses pages of unapproved origins. A plain `curl -X POST`
  to the route on a node that feeds an archive now gets 403, and the error
  message shows the full command. With the header, a request without
  `content-type: application/json` gets 415, and one with an empty or invalid
  JSON body gets 400 ([#64](https://github.com/minanode/mina-rust/pull/64))

### Fixed

- **Node**: serve staged-ledger answers of up to 192 MiB over libp2p. Before, a
  node reset the stream when an answer exceeded its 64 MiB per-peer queue plus
  the client's receive window, about 67 MB for an idle server and a fresh 256
  KiB window. So no Rust node could serve a devnet bootstrap, whose answer is
  about 172 MB, to an ordinary libp2p client. An answer over the limit, or one
  whose measured size the send budgets have no room for, now gets an empty
  answer instead of a stream reset. A request the budgets can't admit still gets
  the capacity error
  ([#60](https://github.com/minanode/mina-rust/pull/60))

## [0.22.2] - 2026-11-18

0.22.2 fixes how the node verifies and fetches blocks with many zkApp proofs.
On devnet, a 0.22.1 node fell behind the chain on such blocks, and a fresh node
with 0.22.1's limits could not sync. Every node runner should upgrade before
proof-heavy zkApp traffic reaches mainnet. The node also verifies each
transaction and zkApp proof once. See
[the release notes](docs/release/0.22.2.md).

### Added

- **Web node**: a link preview card. A minaweb.org link shared in a chat app or
  on a social site now shows an image, title and description, in the style of
  the minanode.org card ([#48](https://github.com/minanode/mina-rust/pull/48))

### Changed

- **Node**: verify each transaction proof and zkApp proof once. A proof the
  node already accepted, from the snark pool or the transaction pool, is not
  verified again when a block includes it. `MINA_VERIFY_EVERY_PROOF` turns this
  off ([#57](https://github.com/minanode/mina-rust/pull/57))

### Removed

- **Node**: remove the `POST /make_heartbeat` route and the signed heartbeat
  behind it, left over from the web node leaderboard, and the external SNARK
  worker module, which was never compiled
  ([#47](https://github.com/minanode/mina-rust/pull/47))

### Fixed

- **Node**: verification services run their jobs on the Rayon pool one at a
  time, and pool threads get a 64 MiB stack. A burst of SNARK work and
  transactions could nest verification jobs on one pool thread until it
  overflowed its 2 MiB stack and aborted the node
  ([#49](https://github.com/minanode/mina-rust/pull/49))

- **Node**: zkApp proofs in a block are verified in batches that share one
  verifier setup, instead of rebuilding it for each proof. A block of 12 zkApp
  commands with 15 proof-authorized updates each took minutes to verify; it now
  takes seconds ([#50](https://github.com/minanode/mina-rust/pull/50))

- **Node**: block and transaction proofs whose bulletproof does not have the
  wrap circuit's 15 rounds are refused before verification, as OCaml does.
  Before, a proof with 16 rounds made the verifier panic, which was caught and
  turned into a rejection; shorter proofs failed later checks
  ([#51](https://github.com/minanode/mina-rust/pull/51))

- **Node**: block, transaction and zkApp proofs whose step messages hold more
  than two entries, or two lists of different lengths, are refused before
  verification, as OCaml refuses them when it decodes the proof
  ([#52](https://github.com/minanode/mina-rust/pull/52))

- **Node**: a block's VRF output is hashed at any length, as OCaml does,
  without reading past the end of a short output, and block proofs are checked
  against the state hash OCaml computes for the protocol state
  ([#53](https://github.com/minanode/mina-rust/pull/53))

- **Node**: block and best tip answers from peers are read up to 32 MiB, the
  block gossip limit, instead of 3.5 MB. A block with many zkApp proofs is
  larger than 3.5 MB, and a fresh node could not sync while one was among the
  recent blocks. Answers above 3.5 MB share a 64 MiB node-wide budget, and
  every answer's buffer grows only to its declared length
  ([#54](https://github.com/minanode/mina-rust/pull/54))

- **Web node**: staged ledger messages from relays are read up to 128 MiB
  instead of 16 MiB. The root's staged ledger arrives one scan-state tree per
  message, and a tree full of proof-heavy zkApp commands can pass 16 MiB (37.3
  MB measured on devnet), so a new web node could not start
  ([#55](https://github.com/minanode/mina-rust/pull/55))

## [0.22.1] - 2026-11-06

0.22.1 is a UI release. It has a design pass over the node dashboard and the
web node page, and one dashboard wording fix. The node, consensus and prover
code are unchanged from 0.22.0, so upgrading is optional. See
[the release notes](docs/release/0.22.1.md).

### Changed

- **Web node and dashboard**: a design pass over the web node page and the node
  dashboard. Navigation is grouped, labels are short and values are in mono.
  Every wide table has a phone layout. Start-up says when it is paused, failed
  or blocked by the page, and offline figures say they are from the last
  answer, with Reload in the banner. The dashboard's won slots sit on one axis
  with a Stages panel. minanode.org keeps its look.
  ([#43](https://github.com/minanode/mina-rust/pull/43))

### Fixed

- **Dashboard**: a won slot dropped as `BestTipSuperior` says "Another block
  won. Ours was never sent." 0.22.0 called it a tie-break for the slot, but the
  best tip also wins with a longer chain. At equal length, fork choice compares
  the VRF output before the state hash.

## [0.22.0] - 2026-11-04

0.22.0 speeds up web node sync from distant relays, the web node's start and
its block prover, and adds robustness fixes for staged ledger data. See
[the release notes](docs/release/0.22.0.md) for details and known issues.

### Added

- **Relay**: `--webrtc-sctp-window` (`MINA_WEBRTC_SCTP_WINDOW`, and
  `WEBRTC_SCTP_WINDOW` in the relay kit's `relay.env`) sets the SCTP congestion
  window and the send buffer limit of every rustrtc WebRTC connection a native
  node makes. The default rises from 256 KiB to 1 MiB. The sender is paced, so
  a larger window raises the steady rate, not the burst size. Native libp2p
  connections and the browser's own sending are unchanged.
  ([#22](https://github.com/minanode/mina-rust/pull/22))
- **Web node**: `ledger().latest().account(publicKey)` reads a default-token
  account from the best tip's staged ledger, with its zkApp state as decimal
  field strings and the block height, state hash, ledger hash and ledger kind
  it was read from. The account and the block reference come from one ledger
  snapshot. ([#31](https://github.com/minanode/mina-rust/pull/31))
- **Deployment**: `WASM_ENCODING=br` makes `release.py` and `deploy.sh` upload
  the build's brotli WASM as stored, with `Content-Encoding: br`.
  `check-wasm-encoding.py` checks what the asset host sends each kind of
  client. Without the variable, nothing changes.
  ([#29](https://github.com/minanode/mina-rust/pull/29))
- **Web node**: the Overview and Start-up pages say what a reload does with
  the saved chain: Not saved yet, Saved at #N, or Saved, but a reload syncs
  again, with the reason. `/status` reports it as `frontier_store.saved_chain`.
  The loader and the status use the same restore eligibility rules, on the
  facts the store thread reads from the newest manifest, the attempts record
  and the stored tip's block. Damage that the loader's content checks find on
  restore can still make the node sync again. The loader's checks and outcomes
  are unchanged.
  ([#10](https://github.com/minanode/mina-rust/pull/10))

### Changed

- **Web node**: fetch the staged ledger from two relays at once. The first
  relay sends it from the start as before, and a second relay sends it from the
  scan state's other end (`StagedLedgerPartsFromLast`). The web node joins the
  parts where the two streams meet and cancels both. A node advertises the new
  request and `Cancel` in its WebRTC offer or answer
  (`staged_ledger_from_last`), and neither is sent to a node that did not.
  `P2pLimits::staged_ledger_streams` is 2 in the web node and 1 on native
  nodes. If parts joined from two relays fail the hash check or the rebuild,
  neither relay is rejected, and the rest of the staged ledger phase fetches
  from one relay at a time. The peers behind refused parts are kept across a
  root retarget, at most 1024.
  ([#39](https://github.com/minanode/mina-rust/pull/39))
- **Web node**: a WebRTC peer accepts 16 sync requests at once and advertises
  that as `max_rpc_requests` in its offer and answer. A browser pipelines up to
  what the peer advertised. libp2p peers, and WebRTC peers that advertise
  nothing, keep 5. ([#24](https://github.com/minanode/mina-rust/pull/24))
- **p2p**: the WebRTC staged-ledger stream sends each scan-state tree with its
  completed (`Done`) merge jobs emptied, as OCaml's binable writes a scan
  state. The staged ledger hash is unchanged. On a devnet root stored by a
  long-running node, the answer falls from 79.3 MB to 34.9 MB. The libp2p RPC
  and the frontier store are unchanged.
  ([#25](https://github.com/minanode/mina-rust/pull/25))
- **rustrtc**: on a retransmission timeout (T3), mark every outstanding chunk
  for retransmission, set cwnd to 1 MTU and ssthresh to max(cwnd / 2, 4 MTU),
  and send one packet until the next SACK, as RFC 9260 sections 6.3.3 and
  7.2.3 describe. ([#23](https://github.com/minanode/mina-rust/pull/23))
- **Web prover**: on wasm32, ark-ff multiplies and squares 4-limb fields below
  2^255, the Pasta fields among them, on nine 29-bit limbs instead of four
  64-bit limbs. Field elements keep arkworks' representation, and other
  targets keep the 64-bit code. ark-ff and ark-ff-macros 0.5.0 are vendored
  under `vendor/` through `[patch.crates-io]`.
  ([#14](https://github.com/minanode/mina-rust/pull/14))
- **Web prover**: the block prover uses one thread per logical core, at most
  8, instead of leaving one core to the node.
  ([#15](https://github.com/minanode/mina-rust/pull/15))
- **Prover**: read the SRS's Lagrange basis commitments from a cache file,
  `lagrange_basis_<curve>_<log2 n>.bin`, after a random linear-combination
  check against the SRS. A missing or refused cache is computed as before. A
  native node then writes the computed basis next to its circuit files in
  `~/.mina/circuit-blobs/<circuits>/`. The web build pins its caches. `mina
  internal check-lagrange-cache` checks a cache file.
  ([#16](https://github.com/minanode/mina-rust/pull/16))
- **Prover**: witness generation inverts the denominators of each scalar
  multiplication together, samples each domain's permutation shifts once,
  commits challenge polynomials with the prover thread's SRS, and copies only
  the public input's Lagrange commitments. The witnesses and proofs are
  unchanged, byte for byte.
  ([#17](https://github.com/minanode/mina-rust/pull/17),
  [#18](https://github.com/minanode/mina-rust/pull/18),
  [#19](https://github.com/minanode/mina-rust/pull/19),
  [#20](https://github.com/minanode/mina-rust/pull/20))
- **Web node**: start producing a block 10 s before its slot instead of 20 s,
  so the block builds on a newer best tip. Native nodes keep 6 s.
  ([#21](https://github.com/minanode/mina-rust/pull/21))
- **Web node**: make the verifiers' SRS on the rayon pool during start-up,
  while the genesis config, the verifier indexes and the peer list download.
  If the pool is not ready within 20 s, or failed, the node makes the SRS on
  its own thread as before. Native nodes are unchanged.
  ([#26](https://github.com/minanode/mina-rust/pull/26))
- **Web node**: the boot asks for the glue, the WASM, the genesis config's
  check and every ICE server list at once. It polls the node every 200 ms for
  the first 10 s of the dial, then once a second, and every 5 s once the screen
  has said for a minute that there is no peer.
  ([#27](https://github.com/minanode/mina-rust/pull/27))
- **p2p**: the browser sends its WebRTC offer without `Content-Type`, so the
  GET is a simple CORS request with no preflight. Each dial costs one
  signalling request instead of two.
  ([#28](https://github.com/minanode/mina-rust/pull/28))
- **Web node**: the start screen checks the browser before Start. If WebRTC or
  WebAssembly is off, or cross-origin isolation or shared memory is missing,
  Start is off and the screen names the cause.
  ([#30](https://github.com/minanode/mina-rust/pull/30))
- **Web node**: the start screen lists the six start-up steps, waiting, each
  with a figure from the build (the WASM's size, the relays' names), and links
  "How the web node works". After Start the boot screen keeps the same page
  and runs the same list in place. `MINAWEB_WASM_COMPRESSED_BYTES` adds the
  size the host sends the WASM at to the download step.
  ([#3](https://github.com/minanode/mina-rust/pull/3))

### Fixed

- **Ledger**: a pending-coinbase tree from a peer's staged ledger parts or a
  frontier store must be a complete tree of depth 5. The node recomputes its
  inner hashes from the leaves, checks every stack index against the position
  OCaml's `create_exn'` gives it, and refuses a tree that differs. The error is
  `InvalidPendingCoinbase`.
  ([#11](https://github.com/minanode/mina-rust/pull/11))
- **Proofs**: when a block, transaction or zkApp proof fails verification on a
  node without a work directory, such as the web node, the debug dump returns
  an error instead of panicking. Verification still fails, as before.
  ([#12](https://github.com/minanode/mina-rust/pull/12))
- **Sync**: staged ledger parts from a peer that fail to rebuild reject that
  peer's answer (`SyncAnswerRejected`), and the node asks another peer, as
  OCaml's bootstrap starts over. The node panicked before. Parts from a peer
  and from a frontier store must also have the scan-state tree shape that the
  node builds (`ScanState::check_shape`), and a refusal is logged at warn with
  the peer and the reason.
  ([#13](https://github.com/minanode/mina-rust/pull/13))
- **Uptime tooling**: `tools/uptime-release-gate.py` rejects equal HTTP and
  libp2p ports. `verify_full_proof.py` checks its first two fixtures before it
  builds the unrelated-work control.
  ([#32](https://github.com/minanode/mina-rust/pull/32))
- **Testing**: the heartbeat signing test expects the transaction pool's
  `max_size` and `minimum_fee_per_weight_unit` fields, with values from
  mina-signer 3.1.0. ([#35](https://github.com/minanode/mina-rust/pull/35))
- **Testing**: `mina-node-testing` builds against the current node again, so
  `cargo check --workspace` passes.
  ([#36](https://github.com/minanode/mina-rust/pull/36))
- **Testing**: 10 scenario suites pass again. The `no_recursion` invariant
  allows three actions that dispatch themselves on purpose, up to a limit for
  each. Each test process sets a work directory, and OCaml nodes use the public
  `minaprotocol/mina-daemon:4.0.4-c9e2eac-noble-devnet` image.
  ([#38](https://github.com/minanode/mina-rust/pull/38))
- **Documentation**: the CHANGELOG and the 0.20.1 and 0.21.0 release notes
  drop PR numbers from the repository the releases were prepared in. 0.21.0
  has its own CHANGELOG section.
  ([#33](https://github.com/minanode/mina-rust/pull/33),
  [#37](https://github.com/minanode/mina-rust/pull/37))
- **Documentation**: RELEASING.md describes one `SHA256SUMS` for the native
  and web archives. MINAWEB.md names the Cache Rule's Edge TTL option in full.
  A test checks the cache header `deploy.sh` uploads with.
  ([#34](https://github.com/minanode/mina-rust/pull/34))
- **Web node**: the header's best tip keeps up with the page. It reads the
  shared `/status`, which no poll asks again while the tab is hidden, so a
  page opened then showed a newer block than the header (#583746 under
  #583745). The page asks `/status` again on every navigation, and when the
  Blocks list holds a block above the header's tip.
  ([#4](https://github.com/minanode/mina-rust/pull/4))
- **Web node**: the header's status chip says "Stale", with the tip it last
  had and the answer's age, once `/status` hasn't answered for 20 s, instead
  of the last phase. It said "Synced" over a 20-minute-old answer.
  ([#6](https://github.com/minanode/mina-rust/pull/6))
- **Web node**: the Send page keeps the payments this tab sent across a role
  change's restart and a reload, in the tab's sessionStorage. It keeps the hash,
  sender, recipient, amount, fee, nonce, time sent and status, never a key or
  the memo. Open payments that may still hold a nonce stay; past a limit, the
  oldest superseded open ones go. It keeps at most 20 finished payments and
  drops those sent more than a day ago. A kept payment holds its nonce once the
  restarted node finds it in its pool or a block; until then, and while the
  key's account is unknown, Send waits, with Retry when a lookup fails. If it is
  in neither, the page says so and the next payment competes for its nonce, with
  a button to send the same payment again; the page looks again right before
  signing it, and the pool's Duplicate keeps the nonce held. Nonces are uint32.
  ([#9](https://github.com/minanode/mina-rust/pull/9))

## [0.21.0] - 2026-11-02

0.21.0 launches the web node, a beta on devnet. See
[the release notes](docs/release/0.21.0.md) for details and known issues.

### Added

- **Web node**: sharing with other browsers, off by default: a switch on the
  Peers page, behind a warning that other visitors and modified pages get your
  IP address and that it uses your upload. A sharing page still dials only its
  relays, takes at most 4 browsers they introduce, serves at most 2 bootstraps
  at once (counted from the requests it serves), checks only their public
  addresses and mDNS names, and introduces no one. `--webrtc-sharing-relay`
  introduces only pages that turned it on, within limits per peer key, per
  address and in total; `start-relay.sh` keeps it off unless
  `SHARING_RELAY=on`.
- **Web node**: import a Mina encrypted key file (the JSON OCaml and `mina
  wallet generate` write) on the key screen: pick the file or paste it, and
  type its password. The WASM decrypts it off the page's thread, behind the
  same real-funds warning as a raw key. A held key can also be downloaded as a
  key file for a native node.
- **Web node**: an optional coinbase receiver on the block producer's start
  card, checked by the node's own key check and carried across the role
  change's restart to `run()`, as the native `--coinbase-receiver`. The
  producer pages keep labels, values and status; how stake counts and how the
  expected wins are worked out move to the block producer docs. The slot
  detail and slot rows get the styles the web node's stylesheet missed.
- **Documentation**: the minanode.org docs navigation shows its pages in five
  groups (Get started, Native node, Node roles, Web node, and Reference and
  help), on desktop and mobile and on the docs home. Every docs page is
  revised to the technical-writing and unslop guides, with no URL, section id
  or fact changed. How the web node connects is now titled How the web node
  works.
- **Documentation**: web node launch docs for 0.21.0. minanode.org publishes
  Run the web node yourself, How the web node connects, Run a relay and the
  Docker relay section. The connections page covers sync from the nearest
  relay, the Not checked label, one role per tab and opt-in sharing. Run a
  relay covers `--webrtc-sharing-relay` and keeps Caddy to a private relay.
  The block producer page covers key-file import and export in the web node.
  The home and Get started web node cards link to minaweb.org, the web archive
  has its own 0.21.0 release metadata, and new 0.21.0 release notes list what
  the release ships.
- **Web node**: a Peers page of its own: one row per relay in the build's
  list, connected or not, with whether the link is direct or through TURN, its
  round trip, data in and out, best tip and since when; sharing with other
  browsers shown as off; and a hidden minanode.org docs page, "How the web
  node connects", that it links to. The route, round trip and bytes come from
  the page's own WebRTC connections, without addresses.
- **Web node**: serve the web node page under a strict Content-Security-Policy
  made from each build's origins (no inline script, no eval, no framing), with
  X-Frame-Options and a Permissions-Policy, from every host and the web
  archive; the launch gate checks the exact policy and the browser checks fail
  on any violation. wasm_thread is vendored without eval.

### Changed

- **WebRTC**: remove `--webrtc-signaling-relay`, which introduced every peer to
  every other. `--webrtc-sharing-relay` introduces only pages that turned
  sharing on, within limits. Direct HTTP signalling is unchanged.
  `start-relay.sh` accepts the 0.20.1 release or a build of main, and refuses
  the old flag in `EXTRA_ARGS`.
- **Deployment**: relay2.minaweb.org runs in Hetzner hel1, installed from the
  runbook on a fresh host with sharing on; its peer ID is in the runbook and
  `release.env.example`. The runbook's `hcloud` command now creates relays
  without IPv6, behind the shared firewall and with protection, and its TLS
  step installs the nginx reload hook for renewals.
- **Dashboard**: the first stage of a won slot reads "Scheduled" with its
  clock time, in place of "Won (VRF)" and an offset from the slot. It times
  when the producer picked the slot as its next attempt, not the VRF
  evaluation. The web node shows the same.
- **Web node**: docs links name the docs page ("Block producer docs", "Web
  node docs"), one per page. The Blocks page, an unchecked block and the
  one-role rule link their web node docs sections. "Start-up" on the Overview
  links to that page, and the Pool card reads "Senders with several pending".
- **Web node**: hardening from the security reviews of sharing and key
  handling. The page refuses a saved key that asks for more than 1,200,000
  PBKDF2 iterations, checks that a key carried across a role change derives
  its public key, and asks before deleting the saved copy of a held key. The
  WASM wipes passwords, private keys and Argon2i key material when it drops
  them. The Caddy relay include caps signalling bodies at 128 KiB and is for
  private relays only, and MINAWEB.md says the relay trusts
  `X-Forwarded-For` from any local process.
- **Relay kit**: relays run coturn 4.18.0 built by `build-coturn.sh` from a
  pinned tarball instead of Ubuntu's 4.6.1 (CVE-2026-68554), in a systemd
  sandbox, with a TURN probe that checks its guards. TURN usernames are one
  per address, so `user-quota` caps each address. The journal is the only
  system log (7 days), SSH is key-only, nginx sends HSTS, and new hosts
  upgrade at first boot and reboot for security updates. `firewall.sh` needs
  `SSH_FROM`, and MINAWEB.md has one procedure to turn sharing on.
- **Web node**: ledger queries, block requests and the staged ledger go to the
  nearest relay first, ranked by how fast each answers; far relays get one
  request at a time, and take over when the nearest one times out, stalls,
  drops or sends an answer that fails its checks. A page with a 14 ms and a
  190 ms relay synced in 58 to 69 s, instead of 62 to 181 s. libp2p peers keep
  their order.
- **Deployment**: the minaweb kit takes a list of relays (two at launch, in
  Hetzner fsn1 and hel1): the page dials every one and fetches expiring TURN
  credentials from each relay's own service, renewing each list on its own;
  the Content-Security-Policy, the archive's `--relay`, the launch check (per
  relay, with a `--relay-only` mode) and the runbook (scriptable per-host
  steps, nginx only) follow. One relay still works as before.
- **Web node**: open minaweb.org on a start screen (start the node in this tab,
  or download and run it yourself) instead of downloading and starting the
  node at once; before Start the page loads only its own files. A reload the
  page makes for a role change, the store's reset or a retry starts the node
  straight away; the browser checks assert the rule.
- **Web node**: keep the tab's key across role restarts with no passphrase,
  carried under a one-time non-extractable WebCrypto key in IndexedDB and
  consumed at the next load; a key saved in the browser but locked asks once
  for its own passphrase, and the passphrase screens remain only as a fallback.

### Fixed

- **Web node**: a second tab of the same browser, which can't open the
  frontier store the first tab holds, now says so: one caution banner, and the
  Overview and Start-up show the store as not available in this tab, with no
  reset until the node says the store is open. The node's `/status` gains a
  `frontier_store` field with the store's availability for this. The page
  gives the WASM's size one way (39.2 MB of WebAssembly, with the measured
  compressed size on Start-up), shows the release version on the start
  screen, and opens the run-it-yourself docs in a new tab. Store and key
  explanations move to the How the web node works docs.
- **Web node**: the SNARK worker card always has a fee-recipient field. It
  starts with the key held or saved in the tab and takes any other public key.
  A recipient with an account on chain can ask any fee, so a fresh key no
  longer blocks the worker at 0.004 MINA. Under the 1 MINA account creation
  fee, a recipient with no account keeps Start disabled, with one line and a
  link to the SNARK worker docs, which now cover the fee recipient.
- **Documentation**: the README and Docker guides name the published 0.20.1
  release. The minaweb runbook records the Cloudflare token scope, the pages.dev
  Bulk Redirect and its rule, the edge Cache Rule and the rule that stops the
  RUM beacon. The 0.21.0 notes add the TURN port limit and the funded-payment
  result.
- **WebRTC**: pace SCTP DATA bursts while preserving permitted cwnd overbooking,
  prevent repeated fast retransmits of the same TSN, cancel acknowledged queued
  resends, and honor tail-loss probe deadlines. Add recovery and browser
  receive-drop diagnostics.
- **Sync**: a bootstrap whose root moves one block while a peer is still sending
  the root's staged ledger parts keeps that root, if the snarked ledger is the
  same, instead of fetching the 35 to 40 MiB of parts again for each block. As
  in OCaml's bootstrap, the blocks after it are applied once the staged ledger
  is rebuilt. If the request fails, the sync targets the current root.
- **Web node**: a web node far from its relay (150 to 250 ms) bootstraps. The
  relay's SCTP retransmission timer no longer fires on a browser's delayed SACK
  (RTO floor 1 s, RFC 9260) and its fast-recovery threshold follows the send
  window; the web node pipelines ledger and block requests to a WebRTC peer,
  five at once; and a WebRTC request times out on silence, not slowness, so a
  slow relay is not dropped mid-download. At 160 ms a bootstrap that had not
  finished in 20 minutes takes 4 to 8. WebRTC disconnection reasons are logged
  at info.

## [0.20.1] - 2026-11-02

### Added

- **GraphQL**: add OCaml 4.0.4 pool, bootstrap and scan-state status queries,
  with source-derived schema tests and private-only access. The versioned
  precomputed archive mutation reports the upstream unconfigured-archive error.

- **Consensus**: add a pinned compiled OCaml 4.0.3 differential harness for
  VRF, epoch data, delegation tables and fork choice.

- **Web node**: package a verified, self-contained devnet web archive with a
  loopback server, an exact runtime relay override, and dependency notices
  checked against the WASM and bundled JavaScript closure.

- **Uptime**: prove selected transaction work on a dedicated worker and attach
  OCaml 4.0.3-compatible SNARK work to uptime reports, including its terminal
  zkApp segment behavior.
- **SNARK worker**: embed pinned Mesa prover files and verify offline base,
  merge and zkApp jobs.
- **Documentation**: add interactive OpenAPI documentation (Swagger UI, Stoplight
  Elements, Scalar) to the website, with `cargo xtask` for static spec generation
  ([#2119](https://github.com/o1-labs/mina-rust/pull/2119))
- **Node**: add OpenAPI documentation endpoints (`/api-docs/*`)
  ([#2119](https://github.com/o1-labs/mina-rust/pull/2119))

### Changed

- **Block producer**: evaluate the clock's epoch at once when the tip is still
  in the previous epoch, as OCaml 4.0.4 does. Bind evaluations, completed epochs
  and wins to their epoch data, restart on any change, reject responses from
  older evaluations, check the parent before production, wait for a complete
  exact-hash staking ledger instead of evaluating an empty table, and move the
  VRF cache to format 3. Add multi-step producer traces to the compiled-OCaml
  differential.
- **OCaml compatibility**: qualify archive delivery against pinned 4.0.4 fresh
  and upgraded schemas, document operator migration and history scope, and fix
  fork-export roots to preserve transaction version 4.
- **OCaml compatibility**: reconcile changed 4.0.4 references, fix default
  permission version stability, and update the compiled consensus oracle while
  preserving known epoch-start deferrals.
- **OCaml compatibility**: audit 4.0.4 reference pins, update unchanged sources
  and per-pin validation, and report release drift separately while preserving
  fixture provenance.
- **Consensus**: validate incoming protocol states using the shared producer
  builder, matching OCaml 4.0.4 and preserving producer timestamps.

- **Uptime**: preserve OCaml's zero SOK for terminal zkApp segments and record
  only statement-evidenced exceptions in the local gate; retain pre-sync guards.
- **P2P**: bound raw DTLS/SCTP dispatch and native HTTP signaling responses,
  disconnect local queue offenders and shed the largest association under
  aggregate pressure with private metrics. Keep small healthy sessions alive
  and move message sizing outside queue admission locks.

- **P2P**: bound WebRTC service queues with overload teardown and private metrics;
  settle failed channel opens and reject invalid Identify and Kademlia ordering.
  Preserve event-driven readiness and legacy-peer fallback timers. Apply
  backpressure to full send queues, allow maximum announcement batches and count
  admission rejections once.

- **Web node**: restrict browsers to page-supplied seed relays and make native
  peer-to-peer WebRTC signaling relay opt-in, preserving direct HTTP signaling.

- **Frontend**: remove Sentry error tracking dependencies and services
  ([#2130](https://github.com/o1-labs/mina-rust/pull/2130))
- **CI**: Add `merge_group` trigger to workflows for merge queue support
  ([#2127](https://github.com/o1-labs/mina-rust/pull/2127))
- **CI**: Add path filtering to skip Rust/backend workflows when only frontend
  files change ([#2115](https://github.com/o1-labs/mina-rust/pull/2115))
- Updated `proof-systems` dependencies (`kimchi`, `mina-curves`, `mina-hasher`, `mina-poseidon`, `mina-signer`, `o1-utils`, `poly-commitment`) from `0.2.0` to `0.3.0`.
- Adjusted ledger proofs implementation to align with `proof-systems` 0.3.0 API changes.
- Added `.gemini/` to `.gitignore`.
- Fix linter for latest beta Rust
  ([#2097](https://github.com/o1-labs/mina-rust/pull/2097))
- Bumped up `rsa` from `0.9.7` `0.9.10` and `numb-bigint-dig` from `0.8.4` to
  `0.8.6` ([#2096](https://github.com/o1-labs/mina-rust/pull/2096/))
- **Frontend**: remove old code adding so-called "deployment" information,
  leaking engineer information
  ([#2092](https://github.com/o1-labs/mina-rust/pull/2092))
- **Node**: migrate HTTP server from warp to axum
  ([#2119](https://github.com/o1-labs/mina-rust/pull/2119))

### Fixed

- **Ledger export**: keep token symbols and zkApp URIs that are not UTF-8 byte
  for byte in `mina ledger export` and `mina fork export`, as OCaml writes
  them, instead of replacing them with U+FFFD. Runtime-config readers accept
  OCaml's raw bytes.
- **P2P**: reject malformed peer input at decoding and validation.
- **SNARK pool**: a new best tip no longer drops stored work when the pool
  holds more works than the ledger reads' capacity. The pool reads each
  prover's account once, as OCaml does, keeps works whose read fails and reads
  them again, and never refuses the local worker's read as busy. A job whose
  proof is refused stays scheduled, as in OCaml; releasing it was considered
  and dropped. Each own proof's outcome is logged.
- **GraphQL**: `authorizationKind.verificationKeyHash` of signed and
  unauthorised account updates is the dummy verification key hash, as OCaml
  returns, instead of null.
- **Ledger**: reject malformed sparse ledgers, check scan state invariants and
  return an error when creating an existing account, as OCaml does. Add ledger
  conformance tests.

- **SNARK worker**: prove zkApp account updates whose proofs come from circuits
  with 2^16-row step domains, which panicked the worker on devnet. Make
  in-circuit division total, as OCaml's is, so a zero divisor fails the proof
  instead of panicking.

- **GraphQL**: `scanState` reads only the scan tree counters from the ledger
  service, as OCaml does, instead of building, hashing and discarding every
  scan job.
- **Verification**: malformed proof data is rejected during verification.
- **Proving**: a panic in one proof no longer fails every later job on its
  thread. A poisoned prover SRS is made again, and the SNARK worker, uptime
  prover and native block prover fail only the job that panicked; the block
  prover thread no longer dies, which stopped block production.
- **SNARK worker**: refuse a previous proof with a step domain over 2^16 or an
  evaluation of other than one chunk with an error instead of a panic, remove
  unreachable prover panics, and add custom-gate zkApp jobs (xor, rot, foreign
  field multiplication, lookup gate) and three real 2^16-row devnet jobs to the
  prover corpus.

- **Ledger sync**: match OCaml 4.0.4 by clearing verified empty subtrees,
  replacing reused subtree contents and indexes, and rejecting excess account
  responses. Preserve source ledgers, notify attached masks of subtree writes
  and removals, and suppress empty snark-pool broadcasts.

- **Uptime**: allow the local release gate to select its network consistently
  for the node, runtime config, proof verifier and HTTP signature decoder.

- **Testing**: allow the private Mesa harness to use assigned port ranges,
  a pinned reference daemon and separate producer keys while Rust also sells
  SNARK work.

- **Uptime**: skip genesis and bootstrap placeholders during startup and frontier
  restore, while allowing reports during catch-up from an available frontier.

- **RPC and GraphQL**: answer account lookups before sync, reject malformed
  transaction encodings and public keys, correct query descriptions, and keep
  wide command nonces as JSON integers.
- **Development Tools**: pin OCaml reference checks to Mina 4.0.3 and reuse
  inherited build slots for nested release commands, serializing concurrent
  descendants.
- **Web node**: renew expiring TURN credentials without restarting working
  connections, validate relay addresses, make web archives reproducible, and
  enforce launch-preflight and failure-screen regression checks. Reject invalid
  ICE renewals while retaining the last good configuration and retrying.
- **Web node**: share exact MINA account summaries across key, send and account
  screens; cover sender-specific nonces and earliest stake activation; fail the
  key-leak gate on worker, message and storage findings, including late nested
  worker registrations and every fetch header form; answer role chain reads
  before the first tip.

- **Block producer**: handle terminal-epoch startup and finish VRF evaluation
  without overflow at the maximum protocol slot. Keep early next-epoch
  evaluation disabled pending generation and ledger-completeness guards;
  ignore legacy VRF cache progress that may contain false losses.

- **Memory**: encode staged-ledger replies from shared parts into an exactly
  sized buffer, avoiding the reply deep clone and nested serialization buffer.

- **Block producer**: include the first evaluated slot in remaining-slot
  statistics and correct the OCaml 4.0.3 catch-up references.

- **Block producer**: revalidate delayed VRF epoch data after sleep or catch-up,
  preserve current and future won slots, and ignore obsolete table responses.

- **Uptime**: retry circuit loading and retain local production events across
  forks with OCaml first-event subscription semantics. Add a verified dry-run
  release gate and operator documentation.

- **Transaction pool**: read ledger accounts asynchronously with bounded requests,
  ordered results and tip-change cancellation; retry failed frontier updates
  without delaying producer transaction selection.

- **Node**: recover by resynchronizing after local staged-ledger mismatches or
  failed root commits, pause block production during recovery, and expose the
  failure in node status and dashboard health.
- **Startup**: return clear errors for missing or malformed genesis inputs,
  including consensus constants, on native and web nodes instead of panicking.

- **Web node**: require canonical OCaml prover hashes in same-origin and
  external asset builds. Bound prover bridge initialization and show integrity,
  worker initialization and timeout failures during role startup.

### Dependencies

- Bump react and react-dom from 19.2.3 to 19.2.4 in /website
  ([#2123](https://github.com/o1-labs/mina-rust/pull/2123),
  [#2124](https://github.com/o1-labs/mina-rust/pull/2124))
- Bump aws-config from 1.5.16 to 1.5.18
  ([#2125](https://github.com/o1-labs/mina-rust/pull/2125))
- Bump serde from 1.0.219 to 1.0.228, update private API usage for compatibility
  ([#2089](https://github.com/o1-labs/mina-rust/pull/2089))

## [0.20.0] - 2026-10-28

0.20.0 is a beta release for devnet. See
[the release notes](docs/release/0.20.0.md) for upgrade notes and known issues.

### OCaml node

- **Compatibility**: follow Mesa chains with fork-aware constants, circuits,
  block verification and OCaml peer RPCs.
- **Interoperability**: serve history and ledgers to OCaml peers and produce
  proved blocks on public devnet.
- **Ledger**: keep the root staged ledger over the root snarked ledger after a
  detach, with ledger correctness matching OCaml.

### Added

- **Dashboard**: embed the dashboard in `mina`, with node status, block
  production, SNARK worker controls and local bug reports.
- **Block production**: embed Mesa devnet prover circuits, persist slot
  checking and support native SNARK work including zkApps.
- **Operations**: add Prometheus metrics, `mina report`, `mina triage`,
  saved frontier state enabled by default and checked restores.
- **Ledger**: keep the staking, next epoch and root snarked ledgers' accounts
  on disk; a bootstrap holds one full ledger in memory.
- **Light client**: add `/light/best-tip`, `/light/account/{pk}` and OCaml's
  account Merkle path GraphQL fields.
- **Release**: add Linux x86_64 and arm64 archive tooling, build provenance,
  checksums, licence material and SSH-signed `SHA256SUMS`.
- **Docker**: add a multi-arch image built from the release archives, with
  compose files for a full node, a block producer and a relay.
- **Documentation**: add node-runner guides, requirements and dashboard
  screenshots for minanode.org.
- **Networking**: add an optional signaling-only listener for web nodes
  and a persisted peer identity option.

### Changed

- **HTTP**: bind the operator HTTP API and dashboard to `127.0.0.1` by
  default; use `--http-addr` to change the binding.
- **HTTP**: a dashboard opened at a host name needs `--http-cors-origin`;
  `localhost` and IP addresses work without it.
- **CLI**: read key passwords from `MINA_PRIVKEY_PASS` and `MINA_LIBP2P_PASS`,
  never from the command line.
- **CLI**: refuse key files that other users can access.
- **CLI**: `--network mainnet` selects the embedded mainnet genesis.
- **CLI**: give every environment variable the `MINA_` prefix, take wallet
  amounts and fees in MINA, name the node `--node` everywhere, rename `misc` to
  `keys`, and remove `mina snark`, the catch-up RPC options and
  `wallet send --fee-payer`; see the 0.20.0 CLI upgrade note.
- **GraphQL**: admit zkApp commands as o1js sends them, up to 1.25 MiB, with
  bounded memory per request.
- **Memory**: share transaction and zkApp proofs across holders and cache
  native SNARK-pool proofs on disk by default.
- **Memory**: cache scan-state, block and zkApp proofs on disk; producers keep
  proofs in memory unless started with `--proof-cache`.
- **Memory**: share scan-tree chunks between snapshots, bound diagnostic stats
  and release the last ledger write.
- **Memory**: use jemalloc `narenas:4` by default on x86_64 and check it in
  release packaging.
- **Memory**: use jemalloc on arm64, built for 64 KiB pages, with the same
  `narenas:4` default.
- **Memory**: cap per-block action statistics and reduce temporary web-node
  block-apply allocations.
- **Startup**: run the frontier-store load on at most four threads; a restore
  timeout follows progress.
- **Networking**: server-side WebRTC uses the vendored rustrtc 0.4.9 by
  default through `p2p-webrtc`; `--features p2p-webrtc-rs` opts into the
  previous webrtc-rs backend at build time, with no automatic fallback.
  `mina --version` names the backend.
- **SNARK worker**: select jobs randomly by default, with sequential selection
  available through `--snarker-strategy seq`.
- **Operations**: quiet routine logs and rotate log files.
- **Build**: make Swagger UI opt-in and regenerate default-build notices.
- **Development**: make public-network tests opt-in.

### Fixed

- **Sync**: handle backward epoch changes and retry rejected ledger answers;
  delay peer refusals and avoid serving incomplete child hashes.
- **Sync**: back off and fail over after block-fetch errors, refresh stale tip
  hints, and retry ledger, staged-ledger and block queries that never got an
  answer.
- **Ledger**: retry unreadable disk reads, then exit cleanly instead of
  aborting.
- **Ledger**: back off after a failed refreeze and remove stale accounts files.
- **Ledger**: write the genesis ledger cache atomically.
- **Reliability**: input checks, resource limits and request handling.
- **Networking**: retain useful advertised addresses, bound Kademlia buffers
  and support OCaml's parallel Yamux RPCs.
- **Block production**: prioritize block proving when the native SNARK
  worker also runs; a proof that cannot be read no longer stops the
  node during block validation; that block still fails validation.

### Dependencies

- **Proof systems**: update the Mesa proof-system integration.

## [0.19.0] - 2026-01-08

### Added

- **Documentation**: add Schnorr signatures specification from MinaProtocol/mina
  repository to Researchers section
  ([#1918](https://github.com/o1-labs/mina-rust/pull/1918))
- **Documentation**: add RPC API reference documentation with CI validation
  against o1Labs node, reorganize API docs into dedicated section
  ([#1745](https://github.com/o1-labs/mina-rust/pull/1745))
- **Node**: add top-level documentation for the crate `node`
  ([#1736](https://github.com/o1-labs/mina-rust/pull/1736))
- **CI**: automatically push Docker images for `vX.Y.Z` and `vX.Y` when tag `vX.Y.Z` is created
  ([#1838](https://github.com/o1-labs/mina-rust/pull/1838))
- **Web Node**: fix webnode build, add quality-of-life improvements when running
  webnode in Docker. ([#1778](https://github.com/o1-labs/mina-rust/pull/1778))
- **CI**: add beta channel lint workflow to catch build issues early
  ([#1875](https://github.com/o1-labs/mina-rust/pull/1875))
- **Feature**: Add logging if initial peers are invalid
  ([#1703](https://github.com/o1-labs/mina-rust/pull/1703))

### Fixed

- **Frontend**: Fix security vulnerabilities by upgrading Angular to 19.2.18
  to address XSS vulnerability in SVG script attributes and fix qs DoS
  vulnerability ([#2076](https://github.com/o1-labs/mina-rust/pull/2076))
- **Frontend**: Fixed a bug where user could reach a non-existent page
  with a non-existent block height on the scan state page
  ([#1966](https://github.com/o1-labs/mina-rust/pull/1966))
- **Frontend**: Fixed a bug where text was overlapping in the view.
  ([#1957](https://github.com/o1-labs/mina-rust/pull/1957))
- **CI**: fix version regex in build verification workflows to accept
  variable-length commit hashes (7+ characters) instead of exactly 7, adapting
  to Git's dynamic abbreviation based on repository size, fix
  [#1911](https://github.com/o1-labs/mina-rust/issues/1911)
  ([#1912](https://github.com/o1-labs/mina-rust/pull/1912))
- **Docker compose files**: replace old environment by local in
  docker-compose.block-producer.yml
  ([#1916](https://github.com/o1-labs/mina-rust/pull/1916)
- **CI**: Remove clippy exceptions for large enum/err variants added
  as part of the Rust 1.92 upgrade
  [#1968](https://github.com/o1-labs/mina-rust/pull/1968)

### Changes

- **Frontend**: Upgrade Angular from 19.x to 21.x, migrate templates from
  `*ngIf`/`*ngFor` to `@if`/`@for` control flow syntax, update NgRx to 19.x,
  and remove unused directive imports
  ([#2091](https://github.com/o1-labs/mina-rust/pull/2091))
- Bump webpack-bundle-analyzer from 4.9.0 to 5.1.1 in /frontend
  ([#1958](https://github.com/o1-labs/mina-rust/pull/1958))
- Bump webpack from 5.88.2 to 5.104.1 in /frontend
  ([#1960](https://github.com/o1-labs/mina-rust/pull/1960))
- Bump @sentry/angular from 8.35.0 to 10.32.1
  ([#1965](https://github.com/o1-labs/mina-rust/pull/1965))
- Bump typescript from 5.6.2 to 5.9.3 in /website
  ([#1888](https://github.com/o1-labs/mina-rust/pull/1888))
- **Build System**: rename crate packages to use `mina-` prefix consistently
  (`node` → `mina-node`, `p2p` → `mina-p2p`, `snark` → `mina-snark`,
  `vrf` → `mina-vrf`, `cli` → `mina-cli`) for clearer project identity, fix
  [#1902](https://github.com/o1-labs/mina-rust/issues/1902)
  ([#1925](https://github.com/o1-labs/mina-rust/pull/1925))
- **Frontend**: Renamed `@openmina/shared` to `@mina-rust/shared` and all its references
  ([#1953](https://github.com/o1-labs/mina-rust/pull/1953)
- **Frontend**: Renamed `@openmina/shared` to `@mina-rust/shared` and all its references
  ([#1953](https://github.com/o1-labs/mina-rust/pull/1953)
- **Repository Structure**: reorganize workspace into `crates/`, `libs/`,
  `vendor/`, and `tools/` directories for clearer separation of concerns
  ([#1910](https://github.com/o1-labs/mina-rust/pull/1910))
- **Dependencies**: vendor alloc-test into `vendor/alloc-test` to centralize all
  code in the monorepo ([#1815](https://github.com/o1-labs/mina-rust/pull/1815))
- **Dependencies**: vendor redux-rs into `vendor/redux` to centralize all code
  in the monorepo ([#1814](https://github.com/o1-labs/mina-rust/pull/1814))
- **Build System**: enforce GNU sed on macOS, require `brew install gnu-sed`
  for `make fix-trailing-whitespace`, add CI test for cross-platform support,
  fix [#1864](https://github.com/o1-labs/mina-rust/issues/1864)
  ([#1898](https://github.com/o1-labs/mina-rust/pull/1898),
  [#1872](https://github.com/o1-labs/mina-rust/pull/1872)).
  ([#1872](https://github.com/o1-labs/mina-rust/pull/1872))
- **Frontend**: Move `@openmina/shared` and `openmina-styles` from npm packages
  to vendor directory as local file dependencies, simplifying frontend
  dependency management and consolidating all frontend code in the monorepo
  ([#1799](https://github.com/o1-labs/openmina/pull/1799))
- **Dependency**: use tag instead of references of o1-labs/proof-systems, fix
  [[#1674](https://github.com/o1-labs/mina-rust/issues/1674)]
  ([#1673](https://github.com/o1-labs/mina-rust/pull/1673))
- Remove ocaml-interop dependency, fix
  [#1235](https://github.com/o1-labs/mina-rust/issues/1235)
  ([#1646](https://github.com/o1-labs/mina-rust/pull/1646))
- *Build** Update Rust to 1.92 [#1894](https://github.com/o1-labs/mina-rust/issues/1894)
- *CI*: run builds on macos-latest for each patch submission, fixing
  [#1899](https://github.com/o1-labs/mina-rust/issues/1899)
  ([#1900](https://github.com/o1-labs/mina-rust/pull/1900))
- **Docs**: add notes in `.cargo/config.toml` about the magic RUSTFLAGS for WASM
  [#1863](https://github.com/o1-labs/mina-rust/issues/1863)
- **Docs**: Consistent naming of the "web node" across docs
  [#1858](https://github.com/o1-labs/mina-rust/issues/1858)
- **Docs**: Reorganized web node docs with clear audience split
  [#2006](https://github.com/o1-labs/mina-rust/pull/2006)
- **Web Node**: Removed compatible browser gate. Web Node is experimental anyway
  [#2006](https://github.com/o1-labs/mina-rust/pull/2006)
- **Dependencies**: bump up tokio from 1.26.0 to 1.46.1
  ([#2053](https://github.com/o1-labs/mina-rust/pull/2053))
- **Web Node**: Standardized WebRTC peer address to Multiaddr and deprecated
  old "WebRTC-Multiaddrish" format [#2052](https://github.com/o1-labs/mina-rust/pull/2052)

### Removed

- **Ledger**: remove FFI codebase and `port_ocaml` module, fix
  [#1235](https://github.com/o1-labs/mina-rust/issues/1235)
- **Build**: remove unused Docker files from `tools/testing/docker` and
  corresponding Makefile targets
- **Frontend**: remove outdated `frontend/functions` directory containing unused
  Firebase Cloud Functions
- **CI**: remove network debugger from CI
  ([#1700](https://github.com/o1-labs/mina-rust/pull/1700))
- **CI**: remove setup-ocaml from CI
  ([#1879](https://github.com/o1-labs/mina-rust/pull/1879))
- **Web Node**: Removed web-node-secrets.json format and unified key handling
  across documentation to use standard encrypted key format
  ([#1917](https://github.com/o1-labs/mina-rust/issues/1971))
- **CLI** Removed `-web-node-secrets` flag from `mina misc mina-key-pair`
  ([#1917](https://github.com/o1-labs/mina-rust/issues/1971))

## [0.18.1] - 2025-11-20

### Added

- **Documentation**: Add comprehensive API endpoints reference for the Node
  Dashboard, documenting all endpoints and specific data fields used by the
  frontend ([#1566](https://github.com/o1-labs/mina-rust/issues/1566))

### Fixed

- **Docker Compose**: Fix frontend black screen issue by changing environment
  from `compose` to `local` and exposing port 3000 for rust node HTTP API (hotfix `v0.18.1`)
  from `compose` to `local` and exposing port 3000 for mina-node HTTP API
  ([#1649](https://github.com/o1-labs/mina-rust/pull/1649))

### Changed

- **Dependencies/proof-systems**: bump up proof-systems to 282faf5
  ([#1662](https://github.com/o1-labs/mina-rust/pull/1662))
- **Tests**: removed unused tests and fixed tests
  ([#1682](https://github.com/o1-labs/mina-rust/pull/1682))

## [0.18.0] - 2025-11-04

### OCaml node

- Update the CI and code to compare with the latest release 3.3.0-alpha1-6929a7e
  ([#1454](https://github.com/o1-labs/mina-rust/pull/1454))

### Added

- **Frontend**: add production seed nodes for the production environment
  ([#1837](https://github.com/o1-labs/mina-rust/issues/1837)
- **Website**: Update Docusaurus to version 3.9.2 from 3.9.1 for latest
  features and bug fixes
  ([#1583](https://github.com/o1-labs/mina-rust/pull/1583))
- **Website**: Migrate deprecated `onBrokenMarkdownLinks` configuration option
  to the new `markdown.hooks.onBrokenMarkdownLinks` format for Docusaurus v4
  compatibility ([#1583](https://github.com/o1-labs/mina-rust/pull/1583))
- **Development Tools**: Add `setup-taplo` and `setup` Makefile targets to
  simplify development environment setup. Update `release-validate` script to
  test only packages that are tested in CI, avoiding untested packages with
  failing tests
  ([#1573](https://github.com/o1-labs/mina-rust/pull/1573))
- **CI**: Add validation workflows for block producer nodes infrastructure,
  including connectivity and API capability testing similar to plain nodes
  ([#1571](https://github.com/o1-labs/mina-rust/pull/1571))
- **Website**: Add block producer nodes documentation page with GraphQL query
  examples for latest canonical block and transaction information. Include note
  that block production functionality is under development
  ([#1571](https://github.com/o1-labs/mina-rust/pull/1571))
- **CLI**: add GraphQL introspection and execution commands under `mina
  internal graphql`. Three new commands enable dynamic endpoint discovery
  (`list`), detailed schema inspection (`inspect <endpoint>`), and arbitrary
  query execution (`run [query]`) with support for multiple input methods
  (command line, stdin, file) and variables. All commands use GraphQL
  introspection API for dynamic discovery without hardcoded endpoints. CI tests
  validate commands against o1Labs infrastructure
  ([#1565](https://github.com/o1-labs/mina-rust/pull/1565))
- **CI**: add devnet and mainnet Caml nodes to remote GraphQL test suite to
  ensure compatibility between Rust and OCaml implementations
  ([#1542](https://github.com/o1-labs/mina-rust/pull/1542))
- **CI**: add workflow to test GraphQL queries with the OCaml node
  ([#1465](https://github.com/o1-labs/mina-rust/pull/1465))
- **Website**: add o1Labs infrastructure entry, describing the nodes managed by
  o1Labs, including seed and plain nodes
  ([#1430](https://github.com/o1-labs/mina-rust/pull/1430)). The infrastructure
  is tested accordingly in the CI at every push.
- **Website**: add comparison list of implemented and missing GraphQL endpoints
  ([#1486](https://github.com/o1-labs/mina-rust/pull/1466))
- **Frontend**: use a Makefile for scripts in package.json
  ([#1468](https://github.com/o1-labs/mina-rust/pull/1468))
- **Frontend**: define one Makefile target per build configuration
  ([#1469](https://github.com/o1-labs/mina-rust/pull/1469))
- **Frontend**: revamping the Docker image, and provide a better support and
  documentation for the different configuration.
  ([#1473](https://github.com/o1-labs/mina-rust/pull/1473))
- **Website**: add "Join devnet" page with instructions for community members to
  join the devnet program and test the Rust node implementation
  ([#1425](https://github.com/o1-labs/mina-rust/issues/1425))
- **Website**: add documentation guidelines
  ([#1493](https://github.com/o1-labs/mina-rust/pull/1493))
- **Website**: add search bar with Algolia
  ([#1493](https://github.com/o1-labs/mina-rust/pull/1509))
- **Ledger/ZkAppCommand**: show how to build a ZkAppCommand from scratch, with
  dummy values ([#1514](https://github.com/o1-labs/mina-rust/pull/1514))
- **CI/Documentation**: add a script to check the references to the OCaml code
  ([#1525](https://github.com/o1-labs/mina-rust/pull/1525)).
- **mina-node-account**: move tests into `node/account/tests`, document the
  library and run the tests in CI
  ([#1540](https://github.com/o1-labs/mina-rust/pull/1540)).
- **Ledger**: add tests to verify some properties transaction application
  should have on the ledger. Also, document the different types of transactions
  that can be used to modify the ledger
([#1541](https://github.com/o1-labs/mina-rust/pull/1541))
- **CLI**: introduce a subcommand `wallet` to be able to send transactions, get
  the public key and address from the secret key, get balance and generate
  wallets from the CLI. End-to-end tests are added in the CI and a new target
  `make test-wallet` has been added. This focuses on basic payments
  ([#1543](https://github.com/o1-labs/mina-rust/pull/1543))
- **Makefile**: add targets to only build and run tests of the package
  `mina-node-native` ([#1549](https://github.com/o1-labs/mina-rust/pull/1549))
- **CI**: add a step in tests to run the unit/integration tests of the package
  `mina-node-native` ([#1549](https://github.com/o1-labs/mina-rust/pull/1549))
- **Tests**: add account creation test cases for payment and coinbase
  transactions, verifying correct handling of account creation fees during
  the first pass of transaction application
  ([#1581](https://github.com/o1-labs/mina-rust/pull/1581))
- **tools**: remove stack allocation from tools
  ([#1576](https://github.com/o1-labs/mina-rust/pull/1576))

### Changed

- **Development Tools**: Update taplo configuration to exclude `node_modules` and
  `target` directories from TOML formatting checks
  ([#1573](https://github.com/o1-labs/mina-rust/pull/1573))
- **Build System**: Move salsa-simple from tools/ to vendor/ and alphabetize
  workspace members. salsa-simple is a vendored XSalsa20 implementation with
  serde support, not a command-line tool
  ([#1580](https://github.com/o1-labs/mina-rust/pull/1580))
- **CI**: Speed up CI by decoupling test runs from full build completion.
  Created dedicated single-platform build jobs that run only on ubuntu-22.04
  to produce artifacts needed for testing, allowing tests to start as soon as
  those builds complete instead of waiting for all cross-platform matrix builds
  ([#1427](https://github.com/o1-labs/mina-rust/issues/1427))
- **CI**: Update CI to test on specific macOS versions (13, 14, 15) instead of
  only macos-latest, providing better coverage across macOS versions that
  developers are using ([#1421](https://github.com/o1-labs/mina-rust/pull/1421))
- **Website**: update GraphQL API page by extracting all endpoints and run it in
  CI, at every push, with the o1Labs managed plain nodes
  ([#1421](https://github.com/o1-labs/mina-rust/pull/1421)).
- **Frontend**: rename all occurences of openmina.scss to mina-rust.scss
  ([#1467](https://github.com/o1-labs/mina-rust/pull/1467))
- **Website**: bump up to docusaurus 3.9.1
  ([#1500](https://github.com/o1-labs/mina-rust/pull/1500))
- **Dependencies**: move all dependencies to the workspace Cargo.toml
  ([#1513](https://github.com/o1-labs/mina-rust/pull/1513))
- **scan_state**: refactorize `transaction_logic.rs` in smaller modules
  ([#1515](https://github.com/o1-labs/mina-rust/pull/1515))
- **CI/tests**: run the step `build-wasm` for each push and PR to `develop`
  ([#1497](https://github.com/o1-labs/mina-rust/pull/1497))
- **ledger/scan_state/transaction_logic**: update OCaml references in `mod.rs`
  ([#1525](https://github.com/o1-labs/mina-rust/pull/1525))
- **ledger/scan_state/transaction_logic**: move submodule `for_tests` into a
  new file `zkapp_command/for_tests.rs`
  ([#1527](https://github.com/o1-labs/mina-rust/pull/1527)).
- **Ledger/scan-state/transaction-logic**: split
  `ledger::scan_state::transaction_logic::zkapp_command` into submodules in a
  new directory `zkapp_command`
  ([#1528](https://github.com/o1-labs/mina-rust/pull/1528/))
- **Codebase**: remove unused `ledger/src/poseidon/fp.rs` file
  ([#1538](https://github.com/o1-labs/mina-rust/pull/1538))
- **Ledger**: convert unused binary to proper criterion benchmarks. Benchmarks
  are now built as part of the existing build workflows across all platforms,
  reusing build caches for efficiency
  ([#1539](https://github.com/o1-labs/mina-rust/pull/1539))
- **Ledger**: document, clean and add tests for the crate `mina-tree`
  ([#1531](https://github.com/o1-labs/mina-rust/pull/1531).
- **GraphQL**: fixed parsing when neither signature nor proof is given.
  See issue [#1464](https://github.com/o1-labs/mina-rust/issues/1464).
  Fixed in [#1546](https://github.com/o1-labs/mina-rust/pull/1546/)
  ([#1546](https://github.com/o1-labs/mina-rust/pull/1546))
- **transactions**: fixed a typo in `p2p_request_transactions_if_needed` where snark count was used instead of transaction count
  ([#1563](https://github.com/o1-labs/mina-rust/pull/1563)).
- **tools**: remove heartbeat-processors
  ([#1577](https://github.com/o1-labs/mina-rust/pull/1577))
- **tools**: remove producer-dashboard
  ([#1578](https://github.com/o1-labs/mina-rust/pull/1578))
- **CI**: build benches for each PR with the workflow `tests`, and fix the step
  in the workflow `build` by adding the missing SQLx/SQLite setup
  ([#1548](https://github.com/o1-labs/mina-rust/pull/1548))
- **frontend**: remove leaderboard from the frontend
  ([#1579](https://github.com/o1-labs/mina-rust/pull/1579)

### Fixed

- **Development Tools**: Fix `fix-trailing-whitespace` Makefile target to work
  correctly on macOS by removing conflicting `-e` flag in sed command
  ([#1573](https://github.com/o1-labs/mina-rust/pull/1573))

## [0.17.0] - 2025-04-08

### OCaml node

- Update the CI and code to compare with the latest release 3.2.0-alpha1-7f94ae0
  ([#1236](https://github.com/o1-labs/openmina/pull/1236), fix
  [#1158](https://github.com/o1-labs/openmina/issues/1158))
- Update the CI and code to compare with the latest release 3.2.0-beta1-978866c
  ([#1250](https://github.com/o1-labs/openmina/pull/1250))
- Update the CI and code to compare with the latest release 3.2.0-beta2-939b08d
  ([#1285](https://github.com/o1-labs/openmina/pull/1285))

### Added

- **Documentation**: Add instructions to update the OCaml node dependencies.
  ([#1237](https://github.com/o1-labs/openmina/pull/1237))
- **Development Tools**: Automation script for updating OCaml node references
  with comprehensive documentation and CI testing to ensure reproducibility
  ([#1252](https://github.com/o1-labs/openmina/pull/1252))
- **Documentation**: Complete Docusaurus-based documentation website with
  comprehensive guides for node runners, developers, and researchers
  ([#1234](https://github.com/o1-labs/openmina/pull/1234)). It migrates all the
  documentation from `docs` to `website/docs`. It includes SEO metadata and
  social media integration.
- **Documentation**: Developer getting-started guide with automated setup
  scripts for system dependencies, Rust toolchain, Node.js, Docker, and WASM
  tools. This is run nightly and on-demand via PR labels to avoid blocking
  development workflow. ([#1234](https://github.com/o1-labs/openmina/pull/1234)).
- **Development Tools**: Enhanced formatting infrastructure with MDX file
  support and trailing whitespace management
  ([#1234](https://github.com/o1-labs/openmina/pull/1234))
- **Documentation**: add instructions for developers using MacOS based systems,
  and test the installation commands in CI
  ([#1247](https://github.com/o1-labs/openmina/pull/1234)).
- **Development tools**: Add shellcheck to the CI
  ([#1255](https://github.com/o1-labs/openmina/pull/1255))
- **Makefile**: Add `run-block-producer` target with devnet/mainnet support and
  `generate-block-producer-key` target for key generation
  ([#1221](https://github.com/o1-labs/openmina/pull/1221)).
- **Documentation**: add section regarding peers setup and seeds
  ([#1295](https://github.com/o1-labs/openmina/pull/1295))
- **Node**: add `openmina misc mina-encrypted-key` to generate a new encrypted
  key with password, as the OCaml node provides
  ([#1284](https://github.com/o1-labs/openmina/pull/1284/)).
- **CI**: push images on tags and develop to
  [o1labs/mina-rust-frontend](https://hub.docker.com/r/o1labs/mina-rust-frontend)
  and [o1labs/mina-rust](https://hub.docker.com/r/o1labs/mina-rust), and support
  ARM and AMD64, fixing
  [!1336](https://github.com/o1-labs/mina-rust/issues/1336),
  [!1192](https://github.com/o1-labs/mina-rust/issues/1192)
  ([#1337](https://github.com/o1-labs/mina-rust/pull/1337),
  [#1335](https://github.com/o1-labs/mina-rust/pull/1335),
  [#1344](https://github.com/o1-labs/mina-rust/pull/1344),
  [#1340](https://github.com/o1-labs/mina-rust/pull/1340),
  [#2981ecf](https://github.com/o1-labs/mina-rust/commit/2981ecf9519517f69947838407a09ea96f7ff293),
  [#1e9f33f](https://github.com/o1-labs/mina-rust/commit/1e9f33f125dcaab36d9dd2dc17759e3476bc36e8))
- **Documentation**: add release communication checklist
  ([#1390](https://github.com/o1-labs/mina-rust/pull/1390))

### Changed

- **CI**: Generalized build jobs to support multiple platforms (Ubuntu 22.04,
  Ubuntu 24.04, Ubuntu 24.04 ARM, macOS latest), updated test execution to
  ubuntu-latest, and fixed GLIBC compatibility for scenario tests by using
  Ubuntu 22.04 for test binary artifacts to ensure compatibility with Debian
  Bullseye container environment ([#1249](https://github.com/o1-labs/openmina/pull/1249))
- **Build System**: Enhanced Makefile with documentation-related targets and
  comprehensive formatting commands
  ([#1234](https://github.com/o1-labs/openmina/pull/1234))
- Use consistent `use` statements for fields. Replace `mina_hasher::Fp` with
  `mina_curves::pasta::Fp`.
  ([#1269](https://github.com/o1-labs/openmina/pull/1269/)).
- **Proof systems**: Updated proof systems to use same version as OCaml node
- **CI**: set fail-fast to false to prevent cancellation of other jobs
  ([#1305](https://github.com/o1-labs/openmina/pull/1305))
- **Website**: (temporary) new design, for a first release and rename OpenMina
  to "the Mina Russt node"
  ([#1312](https://github.com/o1-labs/openmina/pull/1312)).
- **Codebase**: rename `openmina` to `mina`, the project being officially
  called for now "the Mina Rust node"
  ([#1314](https://github.com/o1-labs/openmina/pull/1312)).
- **Dependencies**: update redux-rs to o1-labs fork, after we moved from
  openmina to o1-labs organization
  ([#1356](https://github.com/o1-labs/mina-rust/pull/1356)).

### Fixed

- **Documentation**: Resolved broken links and bare URL warnings in Rust
  documentation ([#1234](https://github.com/o1-labs/openmina/pull/1234))
- **Build System**: Fixed SQLx compilation errors in lint workflow
  ([#1234](https://github.com/o1-labs/openmina/pull/1234))
- **Formatting**: Standardized markdown and MDX files to 80-character line
  wrapping ([#1234](https://github.com/o1-labs/openmina/pull/1234))
- **Build warnings**: Fix the warnings generated by the missing lifetime
  ([#1244](https://github.com/o1-labs/openmina/pull/1244))

### Dependencies

- bump proc-macro2 from 1.0.93 to 1.0.95
  ([#1230](https://github.com/o1-labs/openmina/pull/1230))
- bump itertools from 0.10.5 to 0.12.0 #1228
  ([#1228](https://github.com/o1-labs/openmina/pull/1228))
- bump aes from 0.8.3 to 0.8.4
  ([#1272](https://github.com/o1-labs/openmina/pull/1272))
- Remove OpenMina forks of arkworks and proof-systems
  ([#1383](https://github.com/o1-labs/mina-rust/pull/1383))
- Bump mio from 1.0.3 to 1.0.4
  ([#1384](https://github.com/o1-labs/mina-rust/pull/1384))

### Other

- Added a `flake.nix` for building the project on nixos/using nix ([#1241](https://github.com/o1-labs/openmina/pull/1241)),
  together with **documentation**: instructions for developers,
  and test the installation commands in CI.

## [0.16.0] - 2025-04-04

### Added

- **GraphQL**: More queries (snark pool, pending snark work, genesis block, ledger status).

### Changed

- **GraphQL**: Added more fields to `daemonStatus` query˙

### Fixed

- **GraphQL**: Some issues with accounts.
- **Block Producer**: Corner case that caused the won slot search to sometimes be interrupted at epoch bounds.

## [0.15.0] - 2025-03-13

### Added

- Restored support for snark workers.
- **Archive**: Support for storing blocks to AWS, GCP and filesystem.
- **Tooling**: WebRTC traffic sniffer.
- **GraphQL**:
  - `sendPayment` mutation.
  - `sendDelegation` mutation.
  - `pooledUserCommands` query.
  - `pooledZkappCommands` query.
  - Various other partially implemented queries expanded to ensure compatibility with the OCaml node.

### Changed

- **P2P**: Wait until full validation is complete before broadcasting transactions and completed works.
- **Transition frontier**: Perform cheap consensus operation first, and then the more expensive proof verification.
- **Transaction pool**: Unified libp2p and webrtc logic for the initial phase of handling transactions received from gossip network. As a result, processing of transactions received during bootstrap is delayed until the initial sync is complete.
- **Transaction pool**: Suspend processing during block production.

### Fixed

- **Transition frontier**: Rare race condition in the case of forks during block production that could result in dropping staged ledgers too early.
- **Webnode**: Replaced tokio channels which had a race condition that could crash the thread on WASM.
- **Transaction pool**: Verify zkApp proofs in a dedicated thread to avoid blocking the state machine.

## [0.14.0] - 2025-01-31

### Changed

- **Rust Toolchain**: Updated the minimum required Rust toolchain to version 1.84.
- **Proofs**: Optimizations (MSM, field inversion) that speed up proof production.

### Fixed

- **P2P**: Correct handling of yamux windows limits
- **P2P**: Wait until full validation is complete before broadcasting blocks.
- **WebRTC/P2P**: Handle propagation of messages received from the WebRTC network to libp2p's gossip network (blocks, snarks and transactions).
- **Transaction pool**: Fixed checks for deep account updates when pre-validating transactions.

### Added

- **Archive mode**: Added support for archive mode, which allows the node to connect to an archiver process and store node data in a database.

## [0.13.0] - 2025-01-06

### Fixed

- **Mempool**: Inside the transaction and snark pool reducers, only broadcast locally injected transactions and producer snarks. Libp2p layer takes care of diffs received from gossip already.
- **P2P**: Don't forget the initial peers list.
- WebRTC connection leaks.
- zkApp transaction proofs are now verified on a separate thread.
- Sometimes produced blocks were broadcasted too early.
- `OneOrTwo::zip` never panics now, on failure it returns an error.

### Changed

- On native, use jemalloc as the default allocator.
- Allocations reduced considerably by using stack-allocated bignums in the VRF evaluator.
- The same thread is now reused to verify all block proofs.
- `RUST_BACKTRACE` is always set to `full` now.

## [0.12.0] - 2024-12-04

### Fixed

- Properly handle time in cases in which the system goes to sleep.
- Various corner cases in block proof production.
- Improved ledgers sync during bootstrap (be smarter about which peers to query).
- **P2P**: More efficient memory usage when managing the p2p state.
- **P2P**: Lower outgoing traffic by being more conservative about what is broadcasted to each peer.
- **P2P**: Better handling of disconnections.
- **VRF**: Correctly handle cases in which the delegator table is empty.
- **Webnode**: Peer connection handling improvements.

### Changed

- **Webnode**: Reduced startup time by loading prover indexes in parallel to the bootstrap process.
- **Webnode**: Faster field operations (faster hashing and proving).
- Improved hashing performance by caching and reusing common prefixes.
- Added more pre-validation checks for blocks received from the network.

### Added

- **Webnode**: Transaction propagation
- **P2P**: Support for specifying the external ip to be advertised.

## [0.11.0] - 2024-10-31

### Added

- **Webnode**: Peer discovery and p2p based signaling (so that webnodes can find each other).
- **Webnode**: Connection authentication.
- Support for specifying external IPs.

### Fixed

- **Ledger**: Fixed a regression introduced in v0.10.0 that caused the ZKApp precondition checks ordering to not match the OCaml implementation's exactly, which resulted in block application failures.
- **Ledger**: Corrected handling of custom tokens in the block application logic.
- **P2P**: Reduced excessive outgoing traffic.
- **P2P**: Yamux fixes and improvements (backpressure).
- **Webnode**: Staging ledger sync timeout.

## [0.10.3] - 2024-10-16

### Added

- Support for name resolution in peer addresses.
- Block producer docker compose setup.
- WASM file containing the webnode is now included in the frontend image.
- Logging output to the filesystem in addition to stdout.
- Webnode: peer discovery and p2p based signaling.

## [0.10.0] - 2024-10-10

### Added

- GraphQL endpoints for o1js.
- Support for batched verification of proofs.
- Enabled full proof verification of completed works included in blocks.

### Changed

- Deduplication of zkApp logic.
- Various internal improvements.

### Fixed

- Regression in the verification zkApp transactions with feature flags (introduced when upgrading proof-systems).
- Potential overflow in yamux.
- Added a missing check for next epoch seed finality

## [0.9.0] - 2024-10-02

### Fixes

- Many bugfixes, performance, security and stability improvements.

## [0.8.14] - 2024-09-18

### Fixed

- Correctly show transaction fee values in the frontend.
- Make sure that incorrectly encoded finite field values are handled properly.

## [0.8.13] - 2024-09-18

### Fixed

- Many stability and security improvements.
- Make the JSON encodings of many kinds of values closer to what the Mina node produces to increase compatibility.

### Changed

- Combined all frontend docker images into a single one configurable at runtime.
- Many internal state machine refactorings.

## [0.8.3] - 2024-09-09

### Fixed

- Handling verification key updates with proof authorization kind.
- Block producer incorrectly discarding blocks if staking ledger between best tip and won slot were different.

## [0.8.2] - 2024-09-06

### Fixed

- Include circuit blobs in docker images, required for block production.
- Add missing bounds to ZkAppUri and TokenSymbol fields.
- Various stability improvements to make sure the node will not crash in certain circumstances.

### Changed

- Root snarked ledger re-syncs now reuse the previously in-progress root snarked ledger instead of starting again from the next-epoch ledger.
- Added `--libp2p-keypair=<path to json>` flag to specify encrypted secret key (with passphrase from `MINA_LIBP2P_PASS` environment variable).

## [0.8.1] - 2024-09-02

### Fixed

- Mempool: handling of missing verification key in the transaction pool.

## [0.8.0] - 2024-08-30

### Added

- Webnode: Streaming ledger sync RPC.
- P2P: Meshsub for gossip.
- P2P: Additional tests.

### Fixed

- Mempool: Various transaction pool issues.
- Poseidon hashing and witness generation when absorbing empty slices.

### Changed

- **Rust Toolchain**: Updated the minimum required Rust toolchain to version 1.80.

## [0.7.0] - 2024-08-02

### Added

- Transaction pool (alpha).
- Support for sending transactions, inspecting the transaction pool and the scan state to the block producer demo.

### Fixed

- P2P layer fixes and improvements.
- Various internal fixes and improvements.

### Changed

- **Rust Toolchain**: Updated the minimum required Rust toolchain to version 1.79.

## [0.6.0] - 2024-07-01

### Added

- Devnet support.
- Callbacks support in the state machine, support in reducer functions for queueing new actions.
- Cache for the genesis and initial epoch ledgers data for faster loading.

### Removed

- Berkeleynet support.

### Changed

- State machine records are now encoded in postcard format.

### Fixes

- General improvements in performance and stability.
- Various P2P layer issues.
- Correct handling of heartbeats in long-running P2P RPCs.
- Genesis snarked mask being overwritten, which sometimes resulted in some ledgers not being found when applying a block.
- State machine record-and-replay functionality issues.
- WASM target restored for the webnode.
- WebRTC P2P protocol restored for the webnode.

## [0.5.1] - 2024-06-01

### Added

- ARM docker builds.

## [0.5.0] - 2024-05-31

### Fixed

- When applying blocks, use the `supercharge_coinbase` value from the block which was being ignored before.
- Incorrect stream being used for RPC responses.
- Allow multiple nodes running on the same host to connect to each other.
- Invalid `delta_block_chain_proof` in block producer.
- Various p2p layer fixes.

### Added

- Support for PubSub in the p2p layer.
- Block producer dashboard, and simulator-based demo.
- Support for parsing `daemon.json` files with custom genesis ledgers.
- Chain ID computation (was hardcoded before).
- Multiple RPC and p2p tests.
- More limits to p2p messages, connections, and parsing.

### Removed

- Support for v1 messages in p2p layer.

## [0.4.0] - 2024-04-30

### Fixed

- Interactions with the ledger service are now async. This fixes situations in which expensive ledger operations could starve the state machine loop.
- Ledger synchronization issue that happens when synchronizing the node during the second epoch.
- Correctly handle the situation in which the best tip changes during staged ledger reconstruction, causing the reconstruct to produce a stale result.
- Various edge cases in p2p layer (error propagation, disconnection, self-connection).

### Added

- Support for `identify` protocol.
- P2P layer testing framework.
- Frontend: Block production page.

### Removed

- Removed rust-libp2p based code, in favor of our own libp2p implementation.

## [0.3.1] - 2024-04-05

### Changed

- Internal improvements to the actions logging mechanism.

### Fixed

- Corrected sync stats for accounts fetching during ledger sync.
- Pruning of kademlia streams and requests.

### Added

- Docker images tagged for each new release.
- Bootstrap process testing on CI.

## [0.3.0] - 2024-03-29

### Changed

- **Rust Toolchain**: Updated the minimum required Rust toolchain to version 1.77.
- **Networking**:
  - **Libp2p Replacement**: Transitioned from libp2p to a custom internal networking implementation. The transition will be finalized in the next release, completely removing the libp2p dependency.
    - **Gossipsub**: Pending support. Current version of the node performs initial bootstrapping but cannot stay synchronized with network broadcasts.
    - **Kademlia**: Partial implementation includes bootstrapping and FIND_NODE server/client functionalities.
    - **Identify Protocol**: Absent in this release, rendering the node unusable as a seed node.
- **Frontend**:
  - **Mobile Compatibility**: Enhanced support for mobile platforms, improving user experience across various devices.

### Fixed

- **Staged Ledger**: Resolved an issue where the ledger reconstruct step would block the state machine.
- **Node Communication**: Fixed a bug where nodes did not respond to ledger queries from bootstrapping peers, enhancing network cooperation.
- **Frontend**:
  - **Test Stability**: Addressed and fixed previously failing tests.
- **Backend**:
  - **HTTP RPC**: Corrected an error triggered when querying the `/state` endpoint.

### Added

- **Bootstrap Efficiency**:
  - **Ledger Synchronization**: Optimized the snarked ledger synchronization process during bootstrap, significantly reducing the time required.
  - **Genesis Ledger Loading**: Enhanced the loading mechanism for the genesis ledger, achieving much faster startup times.
- **Frontend Enhancements**:
  - Network Node DHT view.
  - Network Bootstrap Stats for real-time monitoring of network bootstrap statistics.
  - Main Dashboard view.
- **Backend Improvements**:
  - **JsonPath Support**: Enhanced the `/state` HTTP RPC endpoint with JsonPath support, offering more flexible state querying capabilities.

## [0.2.0] - 2024-02-29

### Changed

- Default Rust toolchain switched to stable channel (as of 1.75).
- Internal refactoring to how leaf actions in the state machine are organized.

### Fixed

- Node can now connect to the current berkeleynet after updates to:
  - Wire type definitions.
  - Verification, proving and circuits.
  - Ledger and transaction application logic.

### Added

- Ledger tests on CI.

## [0.1.0] - 2024-02-02

### Fixed

- Optimized scan state to reduce memory usage by avoiding duplication of data.
- Updated proof verification to be compatible with the current berkeleynet (rampup4).

### Added

- Introduced support for producing proofs (blocks, payments, zkApp transactions, and merge proofs) compatible with the current berkeleynet (rampup4), with pending support for generating circuits.
- Added the ability to produce blocks (excluding user transactions) for testing purposes.
- Implemented pruning of inferior blocks post synchronization with the best tip.
- Enhanced the testing framework and debugging support as follows:
  - Improved compatibility with the OCaml node within the testing framework.
  - Introduced declarations for essential invariants to be verified by the test framework, simulator, and replayer.
  - Integrated SNARK worker into the simulator for SNARK production.
  - Added functionality to store dumps of blocks and staged ledgers for inspection upon block application failure due to mismatches.

## [0.0.1] - 2023-12-22

First public release.

### Added

- Alpha version of the node which can connect and syncup to the berkeleynet network, and keep applying new blocks to maintain consensus state and ledger up to date.
- Web-based frontend for the node.

[Unreleased]: https://github.com/openmina/openmina/compare/v0.18.1...develop
[0.18.1]: https://github.com/openmina/openmina/compare/v0.18.0...v0.18.1
[0.18.0]: https://github.com/openmina/openmina/compare/v0.17.0...v0.18.0
[0.17.0]: https://github.com/openmina/openmina/compare/v0.16.0...v0.17.0
[0.16.0]: https://github.com/openmina/openmina/compare/v0.15.0...v0.16.0
[0.15.0]: https://github.com/openmina/openmina/compare/v0.14.0...v0.15.0
[0.14.0]: https://github.com/openmina/openmina/compare/v0.13.0...v0.14.0
[0.13.0]: https://github.com/openmina/openmina/compare/v0.12.0...v0.13.0
[0.12.0]: https://github.com/openmina/openmina/compare/v0.11.0...v0.12.0
[0.11.0]: https://github.com/openmina/openmina/compare/v0.10.3...v0.11.0
[0.10.3]: https://github.com/openmina/openmina/compare/v0.10.0...v0.10.3
[0.10.0]: https://github.com/openmina/openmina/compare/v0.9.0...v0.10.0
[0.9.0]: https://github.com/openmina/openmina/compare/v0.8.14...v0.9.0
[0.8.14]: https://github.com/openmina/openmina/compare/v0.8.13...v0.8.14
[0.8.13]: https://github.com/openmina/openmina/compare/v0.8.3...v0.8.13
[0.8.3]: https://github.com/openmina/openmina/compare/v0.8.2...v0.8.3
[0.8.2]: https://github.com/openmina/openmina/compare/v0.8.1...v0.8.2
[0.8.1]: https://github.com/openmina/openmina/compare/v0.8.0...v0.8.1
[0.8.0]: https://github.com/openmina/openmina/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/openmina/openmina/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/openmina/openmina/compare/v0.5.1...v0.6.0
[0.5.1]: https://github.com/openmina/openmina/compare/v0.5.0...v0.5.1
[0.5.0]: https://github.com/openmina/openmina/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/openmina/openmina/compare/v0.3.0...v0.4.0
[0.3.1]: https://github.com/openmina/openmina/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/openmina/openmina/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/openmina/openmina/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/openmina/openmina/compare/v0.0.1...v0.1.0
[0.0.1]: https://github.com/openmina/openmina/releases/tag/v0.0.1
