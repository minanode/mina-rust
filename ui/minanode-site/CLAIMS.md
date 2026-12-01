# minanode.org claims map

This file keeps the site's existing claims, figures and caveats. Pre-release
measurements are coordinator-supplied evidence. Their research notes and run
receipts are retained privately and are not distributed with the source code.

`npm run check:claims` checks that claim IDs match the built pages and checks
external resource links. A `coordinator:` source is explicitly not a local
measurement check. Passing the public check does not independently validate
those figures. The release owner must review them before publication.

The copy lives in [`content/site.ts`](content/site.ts). Claim IDs appear as
`data-claim` attributes in the built pages. Source descriptions below identify
the subject of the private measurement; they do not link to unavailable files.

## Hero and proof points

### C02 Headline

- Page: home, h1.
- Says: "Client diversity for Mina. A native node in Rust. A full node in the
  browser."
- Sources: `coordinator: private pre-release evidence; Headline`
- Figures: none
- Caveat kept: a description of the project, no numbers.

### C03 Hero lead

- Page: home, under the headline; the page description and the Open Graph and
  Twitter text use the same wording.
- Says: "A community-led second Mina client, checked against the OCaml node by
  replaying the chain, checking proofs and comparing fork choice."
- Sources: `coordinator: private pre-release evidence; Hero lead`
- Figures: `replay`, `block proof`, `fork-choice`
- Caveat kept: names the three kinds of check instead of claiming "every step"
  or that all differences are caught (private evidence). The checks ran against
  OCaml 4.0.2 and the archive comparison (C93) against 4.0.3; the version left
  the hero on 28 October 2026.

### C04 Release status

- Page: home and Docs overview badges, Open Graph image; the beta sentence under
  the Docs overview lead.
- Says: "0.23.0 beta"; Open Graph adds "available now". The Docs overview adds
  "0.23.0 is a beta release. Expect changes before it is ready for production."
  The site header carries a "Beta" badge with no claim id.
- Sources: `coordinator: DOCS-V launch copy, 2026-10-24`,
  `coordinator: SITE-BETA, 2026-10-26`
- Figures: `0.23.0`
- Caveat kept: the release was published on 21 November 2026 (C69). The beta
  sentence is the site's one beta warning and appears on the Docs overview only.
  One beta label covers mainnet and devnet: until 21 November 2026 the badge
  read "0.23.0 beta for devnet" and the beta sentence added "Run it on devnet
  and in test setups."

### C84 Devnet sync from scratch

- Page: home, first proof point.
- Says: "Under a minute. Devnet sync from scratch. From an empty data directory,
  via OCaml peers."
- Sources: `coordinator: RC7 fresh sync matrix, 2026-10-28`,
  `coordinator: RC7 Mac install tests, 2026-10-27 and 2026-10-28`
- Figures: `47.12 s`, `47.87 s`, `57.21 s`, `41 s`, `55.1 s`
- Caveat kept: a general bound. Three RC7 runs on a loaded Linux server took
  47–57 s, and four Mac Docker tests 41–55 s.

### C82 Mainnet sync from scratch

- Page: home, second proof point.
- Says: "A few minutes. Mainnet sync from scratch. Most of it is the ledger
  download from OCaml peers."
- Sources: `coordinator: RC7 fresh sync matrix, 2026-10-28`,
  `coordinator: MN-SYNC-AB, 2026-10-27`
- Figures: `290.2 s`, `298.8 s`, `258.5 s`, `482.5 s`, `199.3 s`, `209.6 s`
- Caveat kept: the time depends on peers. RC7 took 290 and 299 s on an idle
  server and 258–483 s under load. An RC4 and main A/B on 27 October found no
  code regression (medians 199 s and 210 s). The card said "Under 3 min" until
  28 October 2026.

### C30 Restart to synced

- Page: home, third proof point.
- Says: "Seconds. Restart to synced. The node replays its saved chain."
- Sources: `coordinator: RC7 Mac install tests, 2026-10-27 and 2026-10-28`,
  `coordinator: RC7 smoke, 2026-10-27`
- Figures: `13.5 s`, `15.6 s`, `27 s`
- Caveat kept: RC7 restarts took 13.5–15.6 s in the Mac Docker tests and up to
  27 s on a loaded Linux server. The card said "Under 20 s" until 28
  October 2026.

### C85 RAM for a devnet full node

- Page: home, fourth proof point.
- Says: "Under 1 GB. RAM for a devnet full node. A few hundred MB once synced."
- Sources: `coordinator: RC7 soak RSS, 2026-10-28`,
  `coordinator: RC7 Mac install tests, 2026-10-27 and 2026-10-28`
- Figures: `356 MiB`, `379 MiB`, `270 MiB`, `330 MiB`, `500 MiB`
- Caveat kept: RC7 devnet follower RSS was 356–379 MiB 1.5–5 h after start; the
  Mac tests read 270–330 MiB ten minutes after sync; sync peaks near 500 MiB. A
  producer or SNARK worker uses more. The Requirements page keeps its own
  figures (C64).

### C86 Raspberry Pi

- Page: home, fourth proof point, the detail line.
- Says: "It runs on a Raspberry Pi."
- Sources: `coordinator: RC7 Raspberry Pi 3 and 4 roll, 2026-10-28`,
  `coordinator: Pi 3 24 h jemalloc run, 2026-10-28`
- Figures: `Pi 4`, `Pi 3`, `24.0 h`
- Caveat kept: a devnet full node on a Pi 4 and on a 1 GB Pi 3, both synced on
  RC7; the Pi 3 ran 24 h without a restart. No worker or producer on a Pi is
  claimed.

## What it is and node roles

### C09 Why a second client

- Page: home, "What it is" lead.
- Says: "Mina has one working node implementation, OCaml. With a second, a bug
  in one no longer has to be a bug in every node."
- Sources: `coordinator: private pre-release evidence; Why a second client`
- Figures: `one working node implementation`, `no longer has to be a bug`
- Caveat kept: "no longer has to be", the summary's own wording; it does not say
  our checks catch every difference.

### C13 Full node

- Page: home, Full node card.
- Says: "Syncs mainnet and devnet from OCaml peers and follows the tip."
- Sources: `coordinator: private pre-release evidence; Full node`
- Figures: `46/46`, `Auro`, `Mainnet and devnet synced`, `Minute-sampled tips`
- Caveat kept: the card's "Working" status is the scorecard's "Working, on
  main". The 46-of-46 Auro tip sample (one m11 gate run) left the card on 28
  October 2026. The card was titled "Follower" before 25 October 2026.

### C15 Block producer: public devnet blocks

- Page: home, Block producer card, with an explorer link labelled "Devnet block
  579510".
- Says: "Produces blocks on mainnet and devnet." (the devnet half)
- Sources:
  `coordinator: private pre-release evidence; Block producer: public devnet blocks`
- Figures: `bestChain(maxLength: 290)`, `12 of the 290`, `579510`,
  `shared devnet producer key`
- Caveat kept: the node produces from a devnet key it shares with another
  producer; the card stopped naming that on 28 October 2026. No count on the
  card, so it doesn't go stale; 579510 is one example block. At
  2026-10-25T03:02Z, 12 of the 290 blocks on Auro's best chain were its own,
  counted by coinbase receiver (private run receipt); the producer's
  `/stats/block_producer` at the same time (private run receipt) listed 22
  canonical, 6 orphaned and 21 discarded attempts. Replaces blocks 577948 and
  577952 (private evidence), cited until 25 October 2026. The card said "Its
  blocks reach devnet's best chain." until 21 November 2026.

### C17 Mainnet blocks

- Page: home, Block producer card.
- Says: "Produces blocks on mainnet and devnet." (the mainnet half), under the
  badge "Working".
- Sources: `coordinator: owner-supplied evidence; first known mainnet block`
- Figures: `one mainnet block`, `canonical`, `7 November 2026`
- Caveat kept: one known mainnet block, made by a third-party operator running
  the Rust node and canonical on 7 November 2026, as the owner announced
  publicly that day. The site does not link the block or name the operator. The
  release's beta label (C04) carries the caution: the card gives no mainnet
  production count. Replaces "Not yet on mainnet", shown until 21 November 2026.

### C18 SNARK worker

- Page: home, SNARK worker card.
- Says: "Produces the transaction SNARK work that block producers buy. Mainnet
  and devnet producers buy its work.", under the badge "Working".
- Sources: `coordinator: private pre-release evidence; SNARK worker`,
  `coordinator: devnet worker totals, 2026-10-28T02:20Z`,
  `coordinator: mainnet worker totals, 2026-11-21T15:00Z`
- Figures: `4,602 bundles`, `1,069 blocks`, `38.37 MINA`, `3,364 bundles`,
  `422 blocks`
- Caveat kept: no count on the card. At 2026-10-28T02:20Z devnet producers had
  bought 4,602 of its bundles in 1,069 blocks, 38.37 MINA in fees. On mainnet, a
  worker asking a fee of 0 had 3,364 bundles in 422 blocks from 6 to 21 November
  2026 (C94). zkApp jobs are not mentioned. The card read "Public devnet" and
  "Devnet producers buy its work." until 21 November 2026.

### C21 Web build: browser-signed transactions

- Page: home, web build text ("and signs and sends transactions over WebRTC").
- Says: "signs and sends transactions over WebRTC".
- Sources:
  `coordinator: private pre-release evidence; Web build: browser-signed transactions`
- Figures: `WebRTC`, `578024`
- Caveat kept: "transactions", not zkApp proofs (private evidence).

## Native and web

### C32 Native build

- Page: home, native build text.
- Says: "A native daemon for every role, with a GraphQL API and a feed to
  OCaml's archive."
- Sources: `coordinator: private pre-release evidence; Native build`
- Figures: `Every node role`, `GraphQL`, `archive`
- Caveat kept: the role cards' text says where each role was shown.

### C05 Mainnet replayed

- Page: home, native build, first metric.
- Says: "Mainnet. Replayed block by block. Every staged-ledger hash matched
  OCaml."
- Sources:
  `coordinator: private pre-release evidence; Mesa mainnet blocks replayed`
- Figures: `15,897`, `548148`, `564044`
- Caveat kept: 15,897 Mesa mainnet blocks, heights 548148–564044. Replay is not
  presented as proof verification (OC04). The count left the page on 28
  October 2026.

### C40 OCaml syncs from it

- Page: home, native build, third metric.
- Says: "Both ways. OCaml syncs from it. A fresh OCaml node syncs with the Rust
  node as its only peer."
- Sources: `coordinator: private pre-release evidence; OCaml syncs from it`
- Figures: `5m55.84s`, `fresh OCaml devnet daemon`, `only configured peer`,
  `exactly the Rust peer`
- Caveat kept: devnet, fresh node, our node as its only peer, one run, which
  took 5m55.84s. The time left the page on 28 October 2026.

### C93 Feeds OCaml's archive

- Page: home, native build, second metric.
- Says: "Archive. Feeds OCaml's archive. Its archive matched one fed by OCaml on
  every main-chain block."
- Sources: `coordinator: archive feed comparison, 2026-10-28`
- Figures: `161`, `580807–580967`, `0 gaps`, `39 OCaml-only fork blocks`
- Caveat kept: main chain only. The Rust feed sends best-chain blocks, so fork
  blocks are only in the OCaml-fed database. Devnet, OCaml 4.0.3 archive and
  daemon, 161 main-chain heights compared over about 7 hours.

### C11 Web node and web build

- Page: home, Web node card, web build text and the web build's second metric.
- Says: "The full node in a browser tab, with nothing to install." and "The same
  Rust code, compiled to WebAssembly. It syncs the chain, verifies proofs, and
  signs and sends transactions over WebRTC." The metric says "No install. Runs
  in a tab. Open the page, press Start and it syncs." The card's status is C83.
- Sources: `coordinator: private pre-release evidence; Web node and web build`
- Figures: `WebAssembly`, `full node in a browser tab`, `syncs the chain`
- Caveat kept: "over WebRTC" is C21. "press Start" joined the metric on 1
  November 2026: since then, nothing loads until the visitor presses Start. The
  public web node at minaweb.org runs on devnet (C83). "syncs mainnet" became
  "syncs the chain" on 1 November 2026, at the owner's request.

### C83 Web node on minaweb.org

- Page: home, Web node card ("Public devnet" badge and a minaweb.org link) and
  the Get started web node card ("Available" badge; "Open it in a browser tab,
  or download it and run it yourself.", with links to minaweb.org and Run the
  web node yourself).
- Says: "Public devnet"; "Available"; the web node runs at minaweb.org and from
  the downloadable web archive.
- Sources: `coordinator: WEB-DOCS-0.21.0 launch copy, 2026-11-01`,
  `coordinator: DOCS-R web node status, 2026-10-25`
- Figures: none
- Caveat kept: 0.21.0 copy, true only once minaweb.org and the 0.21.0 web
  archive are published; deploy it with them, not with native 0.20.1. From 25
  October to 1 November 2026 both cards said "Coming soon" and the home card
  added "It follows this native release shortly."; before 25 October the home
  badge said "Working".

### C24 Download

- Page: home, web build, first metric.
- Says: "39 MB. Download. WebAssembly, about 6.5 MB compressed."
- Sources: `coordinator: TEST-0210-VISITOR, 2026-11-02; download sizes`
- Figures: `39.16 MB`, `6.47 MB`, `Brotli`
- Caveat kept: 39 MB is the WASM unpacked, as the web node's start screen and
  Start-up page show it; 6.5 MB is the Brotli transfer from minaweb.org,
  measured on build 0543d52a6. Until 2 November 2026 the card said "A few MB.
  WebAssembly, compressed.", from a 3.1 MB Brotli transfer of an earlier build.

### C07 Devnet block made in a browser

- Page: home, web build, third metric, with C26.
- Says: "It produced and proved a devnet block in a tab"; the block is canonical
  devnet block 578136.
- Sources:
  `coordinator: private pre-release evidence; Devnet block made in a browser`
- Figures: `578136`, `five linked descendants`
- Caveat kept: the five linked descendants on Auro are the observation behind
  "canonical". Finality is not claimed. It was a home page proof point, with an
  explorer link, until 25 October 2026.

### C26 Block proof

- Page: home, web build, third metric.
- Says: "Block producer. From the browser. It produced and proved a devnet block
  in a tab."
- Sources: `coordinator: private pre-release evidence; Block proof`
- Figures: `42.8 s`, `under load`
- Caveat kept: one block, 578136 (C07); its proof took 42.8 s under load. The
  card said "Under a minute. Block proof." until 28 October 2026.

## Get started and footer

### C50 Release state

- Page: home, "Get started" and the four build cards.
- Says: "Run 0.23.0 beta"; download the archive or run the Docker image, then
  open the dashboard. The web node card links to minaweb.org and the web archive
  (C83); the source card describes building from public source.
- Sources: `coordinator: DOCS-V launch copy, 2026-10-24`
- Figures: `0.23.0`
- Caveat kept: the release and its archives are published (C69). The browser
  build is separate.

### C56 Native release builds

- Page: home, "Get started", native node card.
- Says: "Linux builds for x86-64 and ARM64, with the prover circuits inside."
- Sources: `coordinator: private pre-release evidence; Native release builds`
- Figures: `x86-64`, `ARM64`, `travel inside`
- Caveat kept: Archive contents were checked locally. The archives are in the
  published release (C69). The build embeds the devnet and mainnet circuits
  (C78); the card said "the devnet prover circuits" until 21 November 2026.

### C92 Docker image

- Page: home, "Get started", Docker image card.
- Says: "Docker image. For x86-64 and ARM64. With Docker Desktop it also runs on
  macOS and Windows."
- Sources: `coordinator: RC7 Mac install tests, 2026-10-27 and 2026-10-28`
- Figures: `linux/amd64`, `linux/arm64`, `Apple silicon`
- Caveat kept: four install tests ran it on Apple-silicon Macs. Windows is
  untested, as on the Docker page. Public availability is unverified until
  publish (C69).

## Docs pages

The Docs pages (`/docs/`, 22 to 24 October 2026) are instructions: commands,
flags, file names and what the dashboard shows, checked against the code and
`website/docs/node-runners/`. Their figures and claims are below, in
`content/docs.ts`. Memory, disk and default figures use private,
coordinator-supplied measurements. Long-run memory figures use coordinator RSS
samples dated 24 October 2026. The light client endpoints page (26 October 2026)
uses private, coordinator-supplied endpoint measurements and live checks. Each
claim below identifies its evidence source; these measurements are not
independently validated by the public checker.

The DOCS-IA writing pass (1 November 2026) reworded some claim sentences to the
docs style: semicolons and mid-sentence colons became separate sentences, and
some sentences were split. The quotes below follow the new wording. No figure,
condition or caveat changed.

### C60 Platforms

- Page: Docs overview, the lead; Requirements, the operating system and C
  library rows.
- Says: "a Mina node for mainnet and devnet"; "one program for Linux on x86-64
  or ARM64"; "Linux, x86-64 or ARM64"; "glibc 2.31 or newer".
- Sources: `coordinator: private pre-release evidence; Platforms`
- Figures: `x86-64`, `ARM64`, `glibc floor of 2.31`
- Caveat kept: Linux only; the archives are in the 0.23.0 release (C69). "For
  mainnet and devnet" rests on C13 (syncs both), C17 (mainnet blocks) and C18
  (mainnet work bought); the lead said "for the public devnet" until 21
  November 2026.

### C61 x86-64 CPUs

- Page: Requirements, the CPU row and the paragraph under it.
- Says: "Intel Broadwell or AMD Zen 1, or newer"; "mina uses two sets of x86-64
  instructions, BMI2 and ADX. On an older CPU that lacks either, it stops with
  an illegal instruction error."
- Sources: `coordinator: private pre-release evidence; x86-64 CPUs`
- Figures: `BMI2 and ADX`, `Intel Broadwell`, `AMD Zen 1`, `SIGILL`
- Caveat kept: the page gives a command to check a CPU for both instructions.

### C62 Nothing else to install

- Page: Requirements, the other software row.
- Says: "None at run time. The prover circuits and the dashboard are inside
  mina. Installing needs the tools below."
- Sources: `coordinator: private pre-release evidence; Nothing else to install`
- Figures: `travel inside`, `embeds`, `on by default for the`
- Caveat kept: the devnet and mainnet circuits are both embedded (C78). The row
  said "The devnet circuits" until 21 November 2026.

### C63 Clock

- Page: Requirements, the clock row.
- Says: "Kept in sync by NTP".
- Sources: `coordinator: private pre-release evidence; Clock`
- Figures: `NTP synchronized`
- Caveat kept: none needed.

### C64 Full node memory

- Page: Requirements.
- Says: "Devnet full node, x86_64: about 360 to 380 MiB over 9 hours. Peak 644
  MiB. Mainnet full node, x86_64: about 1.2 GiB over 9 hours. Peak 2.6 GiB. Full
  node: 1 core and 2 GiB RAM to try. 2 cores and 4 GiB suggested."
- Sources: `coordinator: RC7 soak RSS and VmHWM, 2026-10-28T07:4xZ`,
  `coordinator: RC7 release README minimums`
- Figures: `356 MiB`, `379 MiB`, `644 MiB`, `1154 MiB`, `1180 MiB`, `2615 MiB`
- Caveat kept: RC7 nodes about 9 hours after a restart; the range is RSS read
  during the run, the peak is VmHWM since start, which includes the restore. The
  minimums match the release archive's README.txt. Until 28 October 2026 the
  rows were 24 October RSS medians in decimal GB.

### C65 Raspberry Pi 4

- Page: Requirements.
- Says: "Raspberry Pi 4, 4 GB, ARM64. Devnet full node, two 3-hour runs. Steady
  mean 341 and 344 MiB, steady 95th percentile 364 and 368 MiB. Peak 570 and 652
  MiB while catching up."
- Sources: `coordinator: MEM-ARM Pi 4 jemalloc runs 1 and 4, 2026-10-27`
- Figures: `341`, `344 MiB`, `364`, `368 MiB`, `570`, `652 MiB`, `3-hour`
- Caveat kept: the two jemalloc runs of five (the release allocator). Steady is
  from 30 minutes after sync to the end of each run, sampled every 30 s; the
  figures are each run's mean and p95, not a minimum and maximum. Peak is during
  catch-up, before jemalloc returned memory. A monitored devnet node ran beside
  each test node. No worker or producer on a Pi is claimed.

### C66 SNARK worker memory

- Page: Requirements.
- Says: "Devnet node with SNARK worker: about 2.0 to 2.2 GiB over 9 hours. Peak
  2.6 GiB. SNARK worker: 4 cores and 8 GiB RAM to try. 8 cores and 16 GiB
  suggested."
- Sources: `coordinator: RC7 soak RSS and VmHWM, 2026-10-28T07:4xZ`,
  `coordinator: RC7 release README minimums`
- Figures: `2005 MiB`, `2182 MiB`, `2634 MiB`
- Caveat kept: one devnet node with its worker on, about 9 hours after a
  restart; machine capacity is not RSS.

### C67 Block producer memory

- Page: Requirements.
- Says: "Devnet block producer: about 1.3 GiB over 9 hours. Peak 2.7 GiB,
  including the block prover. Block producer: 4 cores and 8 GiB RAM to try. 8
  cores and 16 GiB suggested. A block must be proved within its 90-second slot."
- Sources: `coordinator: RC7 soak RSS and VmHWM, 2026-10-28T07:4xZ`,
  `coordinator: RC7 release README minimums`,
  `coordinator: private pre-release evidence; Block producer memory`
- Figures: `1260 MiB`, `1318 MiB`, `2760 MiB`
- Caveat kept: one devnet producer about 9 hours after a restart; the peak is
  VmHWM since start, which includes its block proofs.

### C89 Apple M4 under Docker

- Page: Requirements.
- Says: "Apple M4, Docker, ARM64. Devnet full node over 10 minutes synced:
  median 322 MiB, peak 370 MiB. Block producer: 1.14 to 1.20 GiB. SNARK worker:
  1.05 GiB, and 1.80 GiB once it loads the zkApp provers."
- Sources:
  `coordinator: Mac install test of the RC6 image, Apple M4 Pro, OrbStack, 2026-10-27`
- Figures: `322 MiB`, `370 MiB`, `10 minutes`, `1.14`, `1.20 GiB`, `1.05 GiB`,
  `1.80 GiB`
- Caveat kept: docker stats every 10 s over about 10 minutes synced, not hours.
  The worker was stopped after it took jobs, so its figure is not a long-run
  peak. One machine, one run each.

### C68 Disk

- Page: Requirements.
- Says: "5 GB free"; "A synced devnet node's data measured 237 MB: 132 MB of
  saved chain state, 70 MB of ledger accounts and 29 MB of proof cache. Logs
  take up to 200 MiB more. 5 GB free leaves room for growth and upgrades."
- Sources: `coordinator: private pre-release evidence; Disk`,
  `coordinator: Mac install test of the RC6 image, Apple M4 Pro, OrbStack, 2026-10-27`
- Figures: `237 MB`, `132 MB`, `70 MB`, `29 MB`, `200 MiB`, `5 GB`
- Caveat kept: one node's data after about 10 minutes synced, with a worker and
  a producer tried; 5 GB is headroom, not a measured upper bound on future disk
  use.

### C69 Release archives and URLs

- Page: Quickstart download step; Install archive list and release notes.
- Says: Linux x86-64 and ARM64 archives for 0.23.0, checked with a signed
  SHA256SUMS list.
- Sources:
  `coordinator: private pre-release evidence; Release archives and URLs`,
  `coordinator: DOCS-V public release URLs, 2026-10-24`
- Figures: `mina-0.23.0-linux-x86_64.tar.gz`, `mina-0.23.0-linux-arm64.tar.gz`,
  `SHA256SUMS`
- Caveat kept: the v0.23.0 release, published on 21 November 2026, lists both
  archives, the web archive, SHA256SUMS and SHA256SUMS.sig at the URLs in
  content/release.ts. The site makes no network request to these URLs until
  clicked.

### C81 Release signing key

- Page: Install, verification step; Quickstart download step.
- Says: SSH signatures verify the checksum list under release@minanode.org; the
  release key fingerprint is pending until the public key is supplied.
- Sources: `coordinator: SIGN1 SSH signing decision, 2026-10-24`
- Figures: `OpenSSH 8.2`, `release@minanode.org`, `file`
- Caveat kept: The fingerprint and allowed_signers entry are visibly pending.
  RELEASE_FINAL=1 rejects either marker. The site serves the tracked
  docs/release/allowed_signers through a public symlink. Once the key is
  supplied, the content check requires its fingerprint to match the constant.

### C70 Work directory and ports

- Page: Run a node, "The work directory" and "Default ports".
- Says: "The node keeps its data in ~/.mina"; "3000 (--port)"; "8302
  (--libp2p-port)".
- Sources: `coordinator: private pre-release evidence; Work directory and ports`
- Figures: `~/.mina`, `3000`, `8302`
- Caveat kept: none needed; they are the code's defaults.

### C71 Logs

- Page: Run a node, Logs.
- Says: "The log rotates at 20 MiB and 10 files are kept, so logs take at most
  200 MiB."
- Sources: `coordinator: private pre-release evidence; Logs`
- Figures: `20 MiB`, `10 files`, `at most 200 MiB`
- Caveat kept: none needed; the code's defaults (`--log-file-size-mb 20`,
  converted with `<< 20`, so MiB).

### C72 Worker fee and job selection

- Page: Run a SNARK worker, "Start the worker with flags" and "How the worker
  chooses a job".
- Says: "The fee is in MINA, and the default is 0.1."; "By default it picks one
  of those jobs at random".
- Sources:
  `coordinator: private pre-release evidence; Worker fee and job selection`
- Figures: `0.1 MINA`, `at random`
- Caveat kept: none needed; the code's defaults.

### C73 The fee rule

- Page: Run a SNARK worker, where the dashboard and the flags set the fee.
- Says: "If your key has no account on chain yet, nodes accept your work only
  with a fee of at least 1 MINA, the account creation fee. A block that bought
  the work would pay the fee to a new account, and creating that account costs 1
  MINA." The dashboard refuses a lower fee for such a key; with `--run-snarker`
  the node starts and warns when the first proof is refused.
- Sources: `coordinator: private pre-release evidence; The fee rule`,
  `coordinator: RC7-FIXES, OCaml snark_pool.ml prover check and transaction logic sub_account_creation_fee, 2026-10-27`
- Figures: `1 MINA`
- Caveat kept: none needed.

### C74 Confirmed after 15 blocks

- Page: Run a SNARK worker, "Work that blocks bought".
- Says: "Work is pending until 15 blocks are on top of its block, and confirmed
  from then on. 15 blocks is Mina's recommended wait for a payment."
- Sources:
  `coordinator: private pre-release evidence; Confirmed after 15 blocks`
- Figures: `Confirmed from 15`, `recommended wait for a payment`
- Caveat kept: "dropped" is named, so confirmed isn't read as final.

### C75 Saved slot checks

- Page: Produce blocks, "Saved slot checks".
- Says: "The files hold no private key, but they reveal your future winning
  slots, so the node makes them readable by you only, with mode 0600."
- Sources: `coordinator: private pre-release evidence; Saved slot checks`
- Figures: `vrf-evaluation`, `0600`, `reveal future`, `no key material`
- Caveat kept: the warning itself.

### C76 Known limitations

- Page: Docs overview, "Known limitations".
- Says: "Hard forks aren't handled yet. Each one will need a new release.";
  "Memory rises slowly on a node that runs for days."; "The browser node is a
  separate build from this native release." The DOCS-STYLE pass (25
  October 2026) removed "We're looking into it." from the memory item, and "on
  Linux x86-64 and ARM64" from the first item, leaving "Devnet only.": through
  Docker Desktop the node also runs on macOS and Windows, and the platforms stay
  in the overview lead (C60). "Devnet only." was removed on 21 November 2026:
  the node runs on mainnet and devnet under one beta label (C04).
- Sources: `coordinator: private pre-release evidence; Known limitations`
- Figures: `port at each hard fork`, `No automatic migration`, `memory creep`
- Caveat kept: no rate for the memory rise on the site; the release notes give
  N-mem's. The browser build remains separate from the native release (C50).

### C77 Source-build toolchains

- Page: Build from source, Prepare.
- Says: "The repository pins Rust 1.92 and Node.js 24.11.0. A native build needs
  no nightly toolchain."
- Sources: `coordinator: private pre-release evidence; Source-build toolchains`
- Figures: `1.92`, `24.11.0`
- Caveat kept: the native build is distinct from formatting and WebAssembly.

### C78 Embedded circuits

- Page: Build from source, Build.
- Says: "The 0.20.1 source embeds the devnet and mainnet prover circuits in the
  default native build. Each file is checked against its pinned SHA-256 before
  use. There is no separate circuit download."
- Sources:
  `coordinator: BP-MN-1 manifests, loader tests and offline gate, 2026-10-28`
- Figures: `0.20.1`, `4.0.2devnet`, `4.0.2mainnet`, `24 per network`
- Caveat kept: the next release's default native build. A build without embedded
  circuits requires pinned local files for mainnet. This does not describe the
  browser loader or claim that 0.20.1 has been published.

### C94 Mainnet worker proof gate

- Page: Run a SNARK worker, introduction.
- Says: "Mainnet producers buy its work. From 6 to 21 November 2026, 422 mainnet
  blocks included 3,364 bundles from a worker asking a fee of 0. In an earlier
  three-hour test, a worker asking 0.0001 MINA sold none."
- Sources: `coordinator: BP-MN-1 clean-cache offline proof gate, 2026-10-28`,
  `coordinator: mainnet worker totals, 2026-11-21T15:00Z`,
  `coordinator: MAINNET-0201 live mainnet worker, 2026-10-29`
- Figures: `422`, `3,364`, `fee of 0`, `6 to 21 November 2026`, `0.0001 MINA`
- Caveat kept: one mainnet worker at a fee of 0, counted by the node's own
  included-work totals (final bundles, pending ones excluded) at
  2026-11-21T15:00Z, across 0.22.1, 0.22.2 and the 0.23.0 code. The 0.0001 MINA
  test ran for about 170 minutes on 29 October 2026, before 0.20.1, and sold no
  work. Until 21 November 2026 the page said: "The 0.20.1 mainnet worker passed
  offline base, merge and zkApp proof tests with embedded circuits. Public
  mainnet work publication, purchases and fees remain untested."

### C79 Source-build measurements

- Page: Build from source, Build.
- Says: "In one clean-source build on a 16-core x86_64 machine, peak sampled
  build RAM was 4.93 GiB, and the target directory plus toolchains took 4.57
  GiB."
- Sources:
  `coordinator: private pre-release evidence; Source-build measurements`
- Figures: `4.93 GiB`, `4.57 GiB`
- Caveat kept: one build; RAM was sampled, and disk is the final sum, not a
  minimum requirement. The DOCS-STYLE pass (25 October 2026) removed the Cargo
  times (5m22s, then 2m03s), which came from a first attempt that stopped on a
  missing rustfmt and a retry that reused its cache; with them went the caveat
  about that failed attempt.

### C80 Release archive build

- Page: Build from source, Verify.
- Says: "Release archives use tools/release/build.sh with cargo-zigbuild and a
  glibc 2.31 floor."
- Sources: `coordinator: private pre-release evidence; Release archive build`
- Figures: `2.31`, `cargo-zigbuild`
- Caveat kept: the page's native build is not the archive build.

### C90 Light best tip size

- Page: Light client endpoints, `GET /light/best-tip`.
- Says: "The answer is 23,546 bytes in binprot and 32,344 bytes in JSON."
- Sources: `coordinator: private pre-release evidence; Light best tip size`
- Figures: `23,546`, `32,344`
- Caveat kept: none needed. The answer holds a fixed-size header and root state
  and 290 body hashes, so the size is the same at every tip of a full frontier.
  Both sizes were measured again on 26 October 2026.

### C91 Light account size

- Page: Light client endpoints, `GET /light/account/{public_key}`.
- Says: "An answer for an account without a zkApp is about 4.8 KB."
- Sources: `coordinator: private pre-release evidence; Light account size`
- Figures: `4,735–4,867`, `4,776`, `4,866`
- Caveat kept: an account without a zkApp; a zkApp account's answer is larger.

### C87 Light request limits

- Page: Light client endpoints, Limits.
- Says: 16 requests in flight for `/light/*` and the GraphQL path fields
  together, refused at once with `busy`; 32 accounts over all pending light
  requests; 32 accounts per membership query; 10 seconds' wait for the node,
  then `timeout`.
- Sources: `coordinator: private pre-release evidence; Light request limits`
- Figures: `More than 16`, `0 or more than 32 accounts`, `no queue`,
  `would exceed 32`, `waits at most 10 s`
- Caveat kept: none needed; they are the code's constants (`routes/light.rs`,
  `crates/node/src/rpc/light.rs`).

### C88 Next ledger window

- Page: Light client endpoints, "Which ledgers a node holds".
- Says: "On 26 October 2026, the 290 blocks between root and tip spanned 580
  slots of 90 seconds, so next was unavailable for about 14.5 hours after the
  epoch began. If every slot had a block, the gap would be about 7.25 hours."
- Sources: `coordinator: private pre-release evidence; Next ledger window`
- Figures: `580 slots of 90 seconds`, `about 14.5 hours`, `7.25 hours`,
  `06:59:40`
- Caveat kept: dated, and tied to the share of slots with blocks. The page gives
  the rule (until the previous epoch's last block is the root) before the
  figure. A node that ran across the boundary served next 14.5 hours after the
  epoch began.

## Removed in the trim

The site was trimmed to a minimal page on 23 October 2026. These claims were on
the first version and are gone, with later removals listed first:

- On 28 October 2026, when the home page moved to general statements: the SNARK
  bundle count (C08, "121 SNARK bundles bought") and peak WASM memory (C25,
  "1,171 MiB"). The numbers behind the remaining cards stay in their entries.

- On 25 October 2026: the footer's "As of" date (C52) and credit line (C53,
  "Builds on the Rust node begun at o1Labs."), removed at the owner's request.
- On 25 October 2026: the browser mainnet sync proof point (C06, "3.7 min.
  Mainnet sync in a browser", private evidence), a one-off timing.
- The OCaml checks table and its section (C34 to C43): chain replay, mainnet and
  devnet proofs, fork choice, block acceptance, sync from Rust, GraphQL, archive
  feed and live tips. The replay stays as a proof point (C05) and the sync from
  Rust as a native metric (C40).
- "How the work is checked" (C44 to C47) and "What is not claimed" with the
  OCaml-check limits (C48, C54). The hero keeps the bounded wording (C03).
- The hero's explorer link (C01), the three "What it is" cards (C10 to C12), the
  devnet sync line (C14), the isolated-network acceptance line (C16), the
  pending zkApp and browser SNARK lines (C19, C23), the web sync line (C20,
  repeated by C06), the web node's block line (C22, repeated by C07), the block
  578136 receipt and its finality note (C27, C28), the replay time (C31), the
  provenance note (C33), the timings note (C49), the release list (C51) and the
  separate circuits line (C55, now part of C56).

## Left out

Never used, because no source supports them: the mock-up's "1,224/1,224 gates
passing" (it is 1,224 tests), the AI agent verifier and agent sandbox, keys
locked in WASM memory on a Rayon pool, an install button, browser restore times,
the UI latency, 0.46 s signing and 0 MiB heap figures. Also left out by choice:
any comparison with the upstream project, and "before" figures that come from
the upstream code.

### C120 Uptime reports and schedule

- Page: Produce blocks, delegation program uptime.
- Says: 0.20.1 sends signed blocks and selected work; opt-in; five-slot
  schedule.
- Sources: `coordinator: private uptime release-gate evidence (UPTIME-0201D)`
- Figures: `0.20.1`, `five slots`, `450`, `90`
- Caveat kept: local verification does not establish service acceptance.

### C121 Uptime circuit memory

- Page: Produce blocks, delegation program uptime.
- Says: allow about 560 MiB above a producer and about 700 MiB more for zkApps.
- Sources: `coordinator: private uptime release-gate evidence (UPTIME-0201D)`
- Figures: `560`, `700`
- Caveat kept: process RSS after circuit loading, not proving peaks.

### C122 Uptime zkApp limitation

- Page: Produce blocks, delegation program uptime.
- Says: 0.23.1 binds zkApp work to the submitter and fee; 0.20.1 to 0.23.0 and
  OCaml 4.0.3 and 4.0.4 do not, and the verifier rejects that work.
- Sources: `coordinator: private uptime release-gate evidence (UPTIME-0201D)`
- Figures: none.
- Caveat kept: no claim of live service acceptance.

## OCaml 4.0.4 source compatibility

The uptime payload, signature domains and worker sources are unchanged from
4.0.3. This is source-comparison evidence, not a new runtime test. Historical
4.0.3 archive results above retain their version: 4.0.4 changes the schema and
archive processing. Protocol-state validation and replay qualification are
tracked separately by OCAML-404-PSCHECK and OCAML-404-REPLAY.
