# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.14.0](https://github.com/Ariestar/sivtr/compare/v0.13.0...v0.14.0) - 2026-12-28

### Added

- make sivtr an attention-first native agent workspace ([#886](https://github.com/Ariestar/sivtr/pull/886))
- *(cli)* add sivtr hook command for zero-mutation shell integration ([#508](https://github.com/Ariestar/sivtr/pull/508))
- remove Space from core and implement Thread Room layout ([#883](https://github.com/Ariestar/sivtr/pull/883))
- *(desktop)* flatten Space layer into unified Thread pool layout ([#882](https://github.com/Ariestar/sivtr/pull/882))
- *(thread)* split Thread content from node-local agent Runs ([#881](https://github.com/Ariestar/sivtr/pull/881))
- *(desktop)* polish Thread sidebar, Version graph and Settings nav ([#880](https://github.com/Ariestar/sivtr/pull/880))
- *(desktop)* unify Thread list with Live section and workspace filter ([#879](https://github.com/Ariestar/sivtr/pull/879))
- *(desktop)* render Markdown and math in Thread Turns ([#876](https://github.com/Ariestar/sivtr/pull/876))
- *(thread)* stream ACP updates through bound continuation ([#875](https://github.com/Ariestar/sivtr/pull/875))
- *(thread)* separate authored and imported Thread listings ([#872](https://github.com/Ariestar/sivtr/pull/872))
- *(thread)* introduce the Thread domain and native workbench ([#884](https://github.com/Ariestar/sivtr/pull/884))
- *(studio)* complete studio workflows and migrate console to Native Shell ([#869](https://github.com/Ariestar/sivtr/pull/869))
- *(studio)* add session revisions, selective forks, cloud history and workbench ([#868](https://github.com/Ariestar/sivtr/pull/868))
- enable attachment payloads by default ([#856](https://github.com/Ariestar/sivtr/pull/856))
- opt-in attachments and TUI lifecycle actions ([#855](https://github.com/Ariestar/sivtr/pull/855))
- record archive-owned session lineage ([#843](https://github.com/Ariestar/sivtr/pull/843))
- bootstrap terminal memory from shell history and fish ([#842](https://github.com/Ariestar/sivtr/pull/842))
- preserve image attachments in the canonical session ([#841](https://github.com/Ariestar/sivtr/pull/841))
- *(session)* enforce lifecycle invariants in the archive ([#824](https://github.com/Ariestar/sivtr/pull/824))
- *(session)* use canonical session refs at the surface ([#810](https://github.com/Ariestar/sivtr/pull/810))
- *(session)* resolve canonical session references ([#809](https://github.com/Ariestar/sivtr/pull/809))
- *(cli)* add native session export ([#808](https://github.com/Ariestar/sivtr/pull/808))
- *(mcp)* expose session delete and native export ([#807](https://github.com/Ariestar/sivtr/pull/807))
- *(session)* assign UUIDv7 canonical ids on import ([#805](https://github.com/Ariestar/sivtr/pull/805))
- *(mcp)* fork archived sessions into a new ACP session ([#800](https://github.com/Ariestar/sivtr/pull/800))
- *(mcp)* resume ACP sessions with an explicit agent command ([#799](https://github.com/Ariestar/sivtr/pull/799))
- *(mcp)* import native transcripts into the session log ([#793](https://github.com/Ariestar/sivtr/pull/793))
- *(semantic)* index embeddings in a batch command, not during search ([#776](https://github.com/Ariestar/sivtr/pull/776))
- *(search)* let agents exclude their own session ([#764](https://github.com/Ariestar/sivtr/pull/764))
- *(mcp)* bound show output and return zoom context ([#762](https://github.com/Ariestar/sivtr/pull/762))
- *(search)* return match evidence and has_more to callers ([#761](https://github.com/Ariestar/sivtr/pull/761))
- *(search)* add memory selector and default MCP source to it ([#760](https://github.com/Ariestar/sivtr/pull/760))
- *(mcp)* surface query warnings and classify user errors ([#759](https://github.com/Ariestar/sivtr/pull/759))
- *(storage)* answer rank queries from SQLite postings ([#730](https://github.com/Ariestar/sivtr/pull/730))
- *(session)* add local session tags ([#721](https://github.com/Ariestar/sivtr/pull/721))
- *(session)* apply retention during background capture ([#722](https://github.com/Ariestar/sivtr/pull/722))
- *(session)* report and repair archive bookkeeping ([#723](https://github.com/Ariestar/sivtr/pull/723))
- *(session)* compare two sessions by record index ([#716](https://github.com/Ariestar/sivtr/pull/716))
- *(session)* filter and bound the local session list ([#714](https://github.com/Ariestar/sivtr/pull/714))
- *(session)* round-trip archive exports with import archive ([#713](https://github.com/Ariestar/sivtr/pull/713))
- *(session)* forget, prune, and recall local archive sessions ([#715](https://github.com/Ariestar/sivtr/pull/715))
- *(share)* refresh live shares from the local archive ([#711](https://github.com/Ariestar/sivtr/pull/711))
- *(web)* scope the web app to tenant homes ([#690](https://github.com/Ariestar/sivtr/pull/690))
- *(share)* materialize device selections as record excerpts ([#689](https://github.com/Ariestar/sivtr/pull/689))
- *(share)* restrict peer shares to selected refs ([#687](https://github.com/Ariestar/sivtr/pull/687))
- *(share)* select refs and worksets from the CLI ([#683](https://github.com/Ariestar/sivtr/pull/683))
- *(cloud)* report and resolve pull conflicts ([#682](https://github.com/Ariestar/sivtr/pull/682))
- *(cloud)* add audit, expired-share cleanup, and retention ([#680](https://github.com/Ariestar/sivtr/pull/680))
- *(cloud)* browse the catalog before hydrating sessions ([#679](https://github.com/Ariestar/sivtr/pull/679))
- *(cloud)* make library and device keys recoverable ([#678](https://github.com/Ariestar/sivtr/pull/678))
- *(sync)* validate cloud targets and report capacity ([#677](https://github.com/Ariestar/sivtr/pull/677))
- *(sync)* run cloud sync automatically in the daemon ([#676](https://github.com/Ariestar/sivtr/pull/676))
- *(acp)* generic recording proxy and ACP provider ([#651](https://github.com/Ariestar/sivtr/pull/651))
- *(capture)* T3 Code provider, persistent capture, setup cloud init ([#648](https://github.com/Ariestar/sivtr/pull/648))
- *(share)* session viewer, expiry cleanup, and share management ([#647](https://github.com/Ariestar/sivtr/pull/647))
- *(share)* record-level selection and web conversation page
- cap and prune attachment blobs ([#847](https://github.com/Ariestar/sivtr/pull/847))
- store attachments as content-addressed blobs ([#846](https://github.com/Ariestar/sivtr/pull/846))
- *(session)* project terminal captures into the event log ([#817](https://github.com/Ariestar/sivtr/pull/817))
- *(session)* add CRUD delete and native export ([#806](https://github.com/Ariestar/sivtr/pull/806))
- *(session)* add canonical-to-native link registry ([#804](https://github.com/Ariestar/sivtr/pull/804))
- *(agents)* add Codex and Pi native writers ([#798](https://github.com/Ariestar/sivtr/pull/798))
- *(sync)* mirror native sessions into the event log ([#796](https://github.com/Ariestar/sivtr/pull/796))
- *(session)* project events into retrieval records ([#792](https://github.com/Ariestar/sivtr/pull/792))
- *(agents)* add the native writer capability matrix ([#791](https://github.com/Ariestar/sivtr/pull/791))
- *(agents)* write Claude native transcripts ([#790](https://github.com/Ariestar/sivtr/pull/790))
- *(session)* replay a stored session into a target agent ([#789](https://github.com/Ariestar/sivtr/pull/789))
- *(acp)* add process transport and run/resume operations ([#788](https://github.com/Ariestar/sivtr/pull/788))
- *(session)* add the single ingest entry point ([#787](https://github.com/Ariestar/sivtr/pull/787))
- *(session)* persist session events (schema v19) ([#786](https://github.com/Ariestar/sivtr/pull/786))
- *(acp)* add synchronous JSON-RPC client core ([#785](https://github.com/Ariestar/sivtr/pull/785))
- *(agents)* add a provider-neutral session reader ([#783](https://github.com/Ariestar/sivtr/pull/783))
- *(session)* add Session and SessionEvent domain ([#782](https://github.com/Ariestar/sivtr/pull/782))
- *(archive)* drop the unread term_df writes with a safe v10 migration ([#765](https://github.com/Ariestar/sivtr/pull/765))
- *(storage)* split record payloads from query metadata ([#729](https://github.com/Ariestar/sivtr/pull/729))
- *(storage)* freeze display ids at ingest ([#728](https://github.com/Ariestar/sivtr/pull/728))

### Fixed

- *(tui)* retry terminal restoration after a borrow conflict ([#860](https://github.com/Ariestar/sivtr/pull/860))
- resolve Thread audit findings across daemon, sync, ACP and desktop ([#878](https://github.com/Ariestar/sivtr/pull/878))
- *(desktop)* wire Thread binding, pagination and truthful cloud state ([#871](https://github.com/Ariestar/sivtr/pull/871))
- *(thread)* gate legacy migration and streamline Thread list queries ([#870](https://github.com/Ariestar/sivtr/pull/870))
- move the web dev server off QQ's local port ([#859](https://github.com/Ariestar/sivtr/pull/859))
- speak the current daemon protocol from the web console ([#858](https://github.com/Ariestar/sivtr/pull/858))
- close the attachment architecture gaps ([#857](https://github.com/Ariestar/sivtr/pull/857))
- capture fish end-to-end and use its XDG config ([#851](https://github.com/Ariestar/sivtr/pull/851))
- close the audit leftovers ([#839](https://github.com/Ariestar/sivtr/pull/839))
- *(core)* restore the unix build ([#823](https://github.com/Ariestar/sivtr/pull/823))
- finish audit follow-ups for embeddings scope and hit mapping ([#780](https://github.com/Ariestar/sivtr/pull/780))
- resolve audit findings for correctness, cache scores, and display ids ([#777](https://github.com/Ariestar/sivtr/pull/777))
- *(workset)* write saved sets atomically ([#758](https://github.com/Ariestar/sivtr/pull/758))
- restore session stack pieces dropped by out-of-order squashes ([#717](https://github.com/Ariestar/sivtr/pull/717))
- *(deps)* update dependency astro to v7.4.14 ([#706](https://github.com/Ariestar/sivtr/pull/706))
- *(deps)* pin dependencies ([#705](https://github.com/Ariestar/sivtr/pull/705))
- *(share)* reject peer selections outside the share root ([#694](https://github.com/Ariestar/sivtr/pull/694))
- *(remote)* time out named pipe control requests ([#693](https://github.com/Ariestar/sivtr/pull/693))
- *(remote)* time out peer request exchange ([#691](https://github.com/Ariestar/sivtr/pull/691))
- *(remote)* avoid holding a blocking lock across pipe accept ([#688](https://github.com/Ariestar/sivtr/pull/688))
- handle shell history continuation lines and duplicates ([#848](https://github.com/Ariestar/sivtr/pull/848))
- *(archive)* refuse to rebuild away capture-only sessions ([#769](https://github.com/Ariestar/sivtr/pull/769))
- *(agents)* keep dsh sessions with unknown lifecycle events ([#763](https://github.com/Ariestar/sivtr/pull/763))
- *(query)* sync before the ranked read snapshot ([#756](https://github.com/Ariestar/sivtr/pull/756))
- *(dsh)* read DeepSeek Harness Desktop v4 sessions ([#719](https://github.com/Ariestar/sivtr/pull/719))
- *(session)* keep terminal logs through crashes and append in O(1) ([#712](https://github.com/Ariestar/sivtr/pull/712))
- *(cloud)* refuse init over a foreign library ([#696](https://github.com/Ariestar/sivtr/pull/696))
- *(agents)* capture Zed ACP threads from the local data root ([#650](https://github.com/Ariestar/sivtr/pull/650))
- *(core)* stats round-trip, T3 refs, sync gate, and OpenCode v2 ([#649](https://github.com/Ariestar/sivtr/pull/649))

### Other

- remove legacy web compatibility shims ([#877](https://github.com/Ariestar/sivtr/pull/877))
- *(desktop)* make Thread detail a workline with cross-Thread selection ([#873](https://github.com/Ariestar/sivtr/pull/873))
- unify archive, share, and web read paths ([#853](https://github.com/Ariestar/sivtr/pull/853))
- unify session identity and remove dead paths ([#840](https://github.com/Ariestar/sivtr/pull/840))
- *(session)* unify the load, delete, and export lifecycle ([#837](https://github.com/Ariestar/sivtr/pull/837))
- *(archive)* type the session origin and drop archive:// ([#835](https://github.com/Ariestar/sivtr/pull/835))
- *(session)* separate captured records from the event log ([#834](https://github.com/Ariestar/sivtr/pull/834))
- trim runner minutes in audit and the slow schedule ([#830](https://github.com/Ariestar/sivtr/pull/830))
- prime the cargo cache from main ([#833](https://github.com/Ariestar/sivtr/pull/833))
- lint once instead of on every matrix leg ([#831](https://github.com/Ariestar/sivtr/pull/831))
- give Rust change detection a merge base ([#829](https://github.com/Ariestar/sivtr/pull/829))
- *(session)* validate event versions and drop the duplicate native hash ([#827](https://github.com/Ariestar/sivtr/pull/827))
- *(session)* unify snapshot ingestion behind one entry ([#825](https://github.com/Ariestar/sivtr/pull/825))
- *(session)* unify session refs and event log identity ([#819](https://github.com/Ariestar/sivtr/pull/819))
- *(cli)* accept canonical refs in session lifecycle commands ([#814](https://github.com/Ariestar/sivtr/pull/814))
- *(cli)* rename native export helper ([#811](https://github.com/Ariestar/sivtr/pull/811))
- *(cli)* remove hidden copy aliases ([#794](https://github.com/Ariestar/sivtr/pull/794))
- *(search)* scan projected part text for regex filters ([#775](https://github.com/Ariestar/sivtr/pull/775))
- *(workset)* canonicalize anchors in linear time ([#757](https://github.com/Ariestar/sivtr/pull/757))
- *(bench)* add retrieval path latency harness ([#755](https://github.com/Ariestar/sivtr/pull/755))
- make read latency independent of archive size and sync health ([#727](https://github.com/Ariestar/sivtr/pull/727))
- *(agents)* make provider identity a string id ([#726](https://github.com/Ariestar/sivtr/pull/726))
- *(zh)* sync session and config reference with English ([#724](https://github.com/Ariestar/sivtr/pull/724))
- remove dead session and record API left by earlier refactors ([#718](https://github.com/Ariestar/sivtr/pull/718))
- *(deps)* use zstd and humantime for cloud compression and durations ([#709](https://github.com/Ariestar/sivtr/pull/709))
- *(share)* accept link, device, and peer through one command ([#710](https://github.com/Ariestar/sivtr/pull/710))
- *(share)* one create path for scope and refs ([#708](https://github.com/Ariestar/sivtr/pull/708))
- *(cloud)* delete settings convenience wrappers ([#704](https://github.com/Ariestar/sivtr/pull/704))
- *(memory)* own query request types in app ([#703](https://github.com/Ariestar/sivtr/pull/703))
- *(mcp)* move WorkSet memory operations into app ([#702](https://github.com/Ariestar/sivtr/pull/702))
- *(storage)* compose reports and pruning in core ([#701](https://github.com/Ariestar/sivtr/pull/701))
- *(cloud)* build one runtime for settings and backend ([#700](https://github.com/Ariestar/sivtr/pull/700))
- *(share)* one create and one revoke command ([#699](https://github.com/Ariestar/sivtr/pull/699))
- delete duplicated share and security paths ([#698](https://github.com/Ariestar/sivtr/pull/698))
- *(share)* finish the peer share command rename ([#697](https://github.com/Ariestar/sivtr/pull/697))
- *(share)* share one materialization pipeline ([#695](https://github.com/Ariestar/sivtr/pull/695))
- *(share)* make share the single sharing surface ([#692](https://github.com/Ariestar/sivtr/pull/692))
- *(cloud)* add env-gated S3 two-device integration test ([#686](https://github.com/Ariestar/sivtr/pull/686))
- *(remote)* use UDS and named pipes for local control ([#685](https://github.com/Ariestar/sivtr/pull/685))
- *(cli)* put cloud session lifecycle under session ([#684](https://github.com/Ariestar/sivtr/pull/684))
- *(share)* expose one transport-neutral share summary ([#681](https://github.com/Ariestar/sivtr/pull/681))
- remove remaining application-layer duplication ([#664](https://github.com/Ariestar/sivtr/pull/664))
- *(remote)* run MCP tools in the MCP server ([#662](https://github.com/Ariestar/sivtr/pull/662))
- *(cli)* run local system commands through core services ([#663](https://github.com/Ariestar/sivtr/pull/663))
- *(cloud)* move cloud and share orchestration into core services ([#661](https://github.com/Ariestar/sivtr/pull/661))
- match the peer, hosted, and cloud command surfaces ([#660](https://github.com/Ariestar/sivtr/pull/660))
- *(remote)* move query and cloud services behind core APIs ([#659](https://github.com/Ariestar/sivtr/pull/659))
- *(remote)* expose the peer share invite and grant flow ([#658](https://github.com/Ariestar/sivtr/pull/658))
- *(share)* move share state and use cases into sivtr-core ([#657](https://github.com/Ariestar/sivtr/pull/657))
- *(cloud)* move S3 transport and credentials into sivtr-cloud ([#655](https://github.com/Ariestar/sivtr/pull/655))
- *(agents)* make provider sources total and preserve pending ACP turns ([#654](https://github.com/Ariestar/sivtr/pull/654))
- *(agents)* event-only readers and incremental ACP decoding ([#653](https://github.com/Ariestar/sivtr/pull/653))
- *(agents)* unify provider parsing behind events and one registry ([#652](https://github.com/Ariestar/sivtr/pull/652))
- *(share)* restore group CLI and unify the share stack ([#646](https://github.com/Ariestar/sivtr/pull/646))
- *(share)* unify scope and record selection on one builder
- *(share)* drop ignored browser seeding tests
- *(share)* share the conversation renderer with the web page
- drop the legacy gzip read path for cloud chunks ([#854](https://github.com/Ariestar/sivtr/pull/854))
- fuzz pure parsers with arbitrary input ([#852](https://github.com/Ariestar/sivtr/pull/852))
- refuse the real archive from test binaries ([#845](https://github.com/Ariestar/sivtr/pull/845))
- *(session)* make the canonical id the public identity ([#836](https://github.com/Ariestar/sivtr/pull/836))
- *(session)* make the global id the only public identity ([#826](https://github.com/Ariestar/sivtr/pull/826))
- *(session)* read records from the event log and drop payloads ([#818](https://github.com/Ariestar/sivtr/pull/818))
- *(archive)* switch ranked and exact reads to events too ([#816](https://github.com/Ariestar/sivtr/pull/816))
- *(archive)* read event-backed sessions without payloads ([#815](https://github.com/Ariestar/sivtr/pull/815))
- *(archive)* drop unused session lineage columns ([#813](https://github.com/Ariestar/sivtr/pull/813))
- *(session)* drop unused fork lineage ([#803](https://github.com/Ariestar/sivtr/pull/803))
- *(agents)* drop the unused reader trait ([#801](https://github.com/Ariestar/sivtr/pull/801))
- *(sync)* cut engine sessions over to the event log ([#797](https://github.com/Ariestar/sivtr/pull/797))
- *(archive)* remove the pre-v18 migration chain ([#795](https://github.com/Ariestar/sivtr/pull/795))
- *(storage)* drop the duplicated light payload blobs ([#779](https://github.com/Ariestar/sivtr/pull/779))
- *(storage)* scope part text by session and drop per-record kind stats ([#778](https://github.com/Ariestar/sivtr/pull/778))
- *(search)* select the ranked top-k without sorting the tail ([#774](https://github.com/Ariestar/sivtr/pull/774))
- *(search)* push metadata bounds into the newest record window ([#772](https://github.com/Ariestar/sivtr/pull/772))
- *(search)* read corpus statistics from per-session rollups ([#771](https://github.com/Ariestar/sivtr/pull/771))
- *(search)* scope the ranked query cache to each workspace ([#770](https://github.com/Ariestar/sivtr/pull/770))
- *(archive)* upsert records by index instead of rewriting the session ([#768](https://github.com/Ariestar/sivtr/pull/768))
- *(archive)* bound the WAL and checkpoint after sync batches ([#767](https://github.com/Ariestar/sivtr/pull/767))
- *(archive)* drop duplicated session index and migrations chain ([#766](https://github.com/Ariestar/sivtr/pull/766))
- *(agents)* centralize provider readers in one catalog ([#725](https://github.com/Ariestar/sivtr/pull/725))
- *(session)* filter the local session list inside SQLite ([#720](https://github.com/Ariestar/sivtr/pull/720))
- *(cloud)* unify pull paths and chunk verification ([#656](https://github.com/Ariestar/sivtr/pull/656))

## [0.13.0](https://github.com/Ariestar/sivtr/compare/v0.12.0...v0.13.0) - 2026-12-04

### Added

- *(share)* hosted web links by default ([#641](https://github.com/Ariestar/sivtr/pull/641))
- *(share)* add capability-backed read-only web view ([#640](https://github.com/Ariestar/sivtr/pull/640))
- *(web)* redesign console surfaces and session navigation ([#638](https://github.com/Ariestar/sivtr/pull/638))
- *(cloud)* offload archive, chunk incrementally ([#637](https://github.com/Ariestar/sivtr/pull/637))

### Fixed

- *(share)* scope hosted chunks and bound bundle decompression ([#644](https://github.com/Ariestar/sivtr/pull/644))
- *(share)* forward owner token through the Pages API proxy ([#642](https://github.com/Ariestar/sivtr/pull/642))
- *(archive)* retain unchanged sessions during incremental sync ([#636](https://github.com/Ariestar/sivtr/pull/636))

### Other

- *(share)* remove the duplicate local share view ([#643](https://github.com/Ariestar/sivtr/pull/643))

## [0.12.0](https://github.com/Ariestar/sivtr/compare/v0.11.1...v0.12.0) - 2026-12-03

### Added

- *(daemon)* add local socket transport and lifecycle hardening ([#633](https://github.com/Ariestar/sivtr/pull/633))
- *(daemon)* route CLI and MCP state through daemon ([#632](https://github.com/Ariestar/sivtr/pull/632))
- *(daemon)* route CLI state commands through daemon ([#630](https://github.com/Ariestar/sivtr/pull/630))
- *(daemon)* own web config cloud and share state ([#629](https://github.com/Ariestar/sivtr/pull/629))
- *(daemon)* serve web library reads locally ([#628](https://github.com/Ariestar/sivtr/pull/628))

### Fixed

- *(daemon)* address stack review findings ([#634](https://github.com/Ariestar/sivtr/pull/634))

## [0.11.1](https://github.com/Ariestar/sivtr/compare/v0.11.0...v0.11.1) - 2026-12-02

### Fixed

- *(cloud)* stabilize S3 writes against R2 resets ([#622](https://github.com/Ariestar/sivtr/pull/622))
- *(renovate)* use cron schedules ([#619](https://github.com/Ariestar/sivtr/pull/619))
- *(renovate)* correct schedule syntax ([#616](https://github.com/Ariestar/sivtr/pull/616))

### Other

- *(renovate)* batch major updates weekly ([#627](https://github.com/Ariestar/sivtr/pull/627))
- run macOS checks for every pull request ([#625](https://github.com/Ariestar/sivtr/pull/625))

## [0.11.0](https://github.com/Ariestar/sivtr/compare/v0.10.0...v0.11.0) - 2026-12-01

### Added

- *(cloud)* store S3 credentials in OS keychain ([#612](https://github.com/Ariestar/sivtr/pull/612))
- *(web)* refine workspace and cloud console ([#611](https://github.com/Ariestar/sivtr/pull/611))
- *(cloud)* garbage collect orphaned remote objects ([#607](https://github.com/Ariestar/sivtr/pull/607))
- *(web)* add unified session history console ([#604](https://github.com/Ariestar/sivtr/pull/604))
- *(cloud)* pin capability chunks for garbage collection ([#608](https://github.com/Ariestar/sivtr/pull/608))

### Fixed

- *(deps)* update rust crate rusqlite to 0.43 ([#597](https://github.com/Ariestar/sivtr/pull/597))
- *(deps)* update rust crate notify to v9 ([#598](https://github.com/Ariestar/sivtr/pull/598))
- *(renovate)* batch initial digest pins ([#601](https://github.com/Ariestar/sivtr/pull/601))
- *(cloud)* retain all cloud-backed sessions ([#614](https://github.com/Ariestar/sivtr/pull/614))
- *(cloud)* retain restored sessions across source sync ([#610](https://github.com/Ariestar/sivtr/pull/610))

### Other

- *(cloud)* cache session content hashes ([#606](https://github.com/Ariestar/sivtr/pull/606))
- *(brand)* use shared logo ([#605](https://github.com/Ariestar/sivtr/pull/605))
- reduce PR gate wall time ([#603](https://github.com/Ariestar/sivtr/pull/603))
- *(deps)* update rust crate rmcp to v3.12.0 ([#596](https://github.com/Ariestar/sivtr/pull/596))
- *(renovate)* batch routine dependency updates ([#599](https://github.com/Ariestar/sivtr/pull/599))

## [0.10.0](https://github.com/Ariestar/sivtr/compare/v0.9.0...v0.10.0) - 2026-11-27

### Added

- *(cloud)* unify encrypted session sync and sharing ([#586](https://github.com/Ariestar/sivtr/pull/586))
- *(storage)* report and reclaim local bytes ([#585](https://github.com/Ariestar/sivtr/pull/585))

### Fixed

- *(deps)* update rust crate notify to v9 ([#590](https://github.com/Ariestar/sivtr/pull/590))
- *(deps)* update rust crate rusqlite to 0.43 ([#588](https://github.com/Ariestar/sivtr/pull/588))
- *(deps)* update dependency @astrojs/starlight to v0.43.2 ([#591](https://github.com/Ariestar/sivtr/pull/591))

### Other

- *(deps)* update dependency @cloudflare/workers-types to v5.20261127.1 ([#595](https://github.com/Ariestar/sivtr/pull/595))
- *(deps)* update rust crate rmcp to v3.12.0 ([#594](https://github.com/Ariestar/sivtr/pull/594))
- *(deps)* update dependency vite to v8.4.0 ([#592](https://github.com/Ariestar/sivtr/pull/592))
- *(deps)* update dependency @types/node to v26.6.11 ([#584](https://github.com/Ariestar/sivtr/pull/584))
- *(deps)* update rust crate zip to v9.8.2 ([#587](https://github.com/Ariestar/sivtr/pull/587))
- *(deps)* update dependency @types/node to v26.6.11 ([#583](https://github.com/Ariestar/sivtr/pull/583))
- *(deps)* update dependency vitest to v5.1.2 ([#581](https://github.com/Ariestar/sivtr/pull/581))
- *(deps)* update rust crate sha2 to v0.11.2 ([#582](https://github.com/Ariestar/sivtr/pull/582))

## [0.9.0](https://github.com/Ariestar/sivtr/compare/v0.8.3...v0.9.0) - 2026-11-25

### Added

- *(agents)* read one current format per provider ([#568](https://github.com/Ariestar/sivtr/pull/568))

### Fixed

- *(search)* name the failed origin in all: warnings ([#182](https://github.com/Ariestar/sivtr/pull/182))
- preserve live daemon control state ([#490](https://github.com/Ariestar/sivtr/pull/490))
- *(deps)* update dependency @astrojs/starlight to v0.42.11 ([#560](https://github.com/Ariestar/sivtr/pull/560))
- *(deps)* update astro monorepo ([#566](https://github.com/Ariestar/sivtr/pull/566))
- *(deps)* update astro monorepo ([#557](https://github.com/Ariestar/sivtr/pull/557))
- *(deps)* update rust crate rusqlite to 0.42 ([#555](https://github.com/Ariestar/sivtr/pull/555))
- *(deps)* update astro monorepo ([#550](https://github.com/Ariestar/sivtr/pull/550))
- *(deps)* update dependency astro to v7.4.8 ([#545](https://github.com/Ariestar/sivtr/pull/545))
- *(deps)* update dependency @astrojs/starlight to v0.42.10 ([#534](https://github.com/Ariestar/sivtr/pull/534))
- *(deps)* update astro monorepo ([#526](https://github.com/Ariestar/sivtr/pull/526))
- *(deps)* update dependency @astrojs/starlight to v0.42.9 ([#523](https://github.com/Ariestar/sivtr/pull/523))
- *(deps)* update dependency astro to v7.4.5 ([#511](https://github.com/Ariestar/sivtr/pull/511))
- *(codex)* restore complete session reads ([#537](https://github.com/Ariestar/sivtr/pull/537))
- *(grok)* refresh cached listing metadata ([#482](https://github.com/Ariestar/sivtr/pull/482))

### Other

- *(deps)* update rust crate iroh to v1.5.0 ([#580](https://github.com/Ariestar/sivtr/pull/580))
- *(deps)* update dependency marked to v18.3.0 ([#579](https://github.com/Ariestar/sivtr/pull/579))
- *(deps)* update rust crate uuid to v1.29.3 ([#578](https://github.com/Ariestar/sivtr/pull/578))
- *(deps)* update rust crate toml to v1.2.3 ([#577](https://github.com/Ariestar/sivtr/pull/577))
- *(deps)* update rust crate ureq to v3.5.2 ([#559](https://github.com/Ariestar/sivtr/pull/559))
- *(deps)* update dependency @types/node to v26.6.10 ([#576](https://github.com/Ariestar/sivtr/pull/576))
- *(deps)* update dependency @types/node to v26.6.10 ([#575](https://github.com/Ariestar/sivtr/pull/575))
- *(deps)* update rust crate regex to v1.13.2 ([#574](https://github.com/Ariestar/sivtr/pull/574))
- *(deps)* update rust crate clap to v4.6.10 ([#573](https://github.com/Ariestar/sivtr/pull/573))
- *(deps)* update dependency wrangler to v4.161.0 ([#563](https://github.com/Ariestar/sivtr/pull/563))
- *(deps)* update dependency dompurify to v3.4.18 ([#567](https://github.com/Ariestar/sivtr/pull/567))
- *(deps)* update rust crate rmcp to v3.10.0 ([#564](https://github.com/Ariestar/sivtr/pull/564))
- *(deps)* update rust crate anyhow to v1.0.105 ([#572](https://github.com/Ariestar/sivtr/pull/572))
- *(deps)* update dependency vitest to v5.1.1 ([#571](https://github.com/Ariestar/sivtr/pull/571))
- *(deps)* update dependency @types/node to v26.6.7 ([#569](https://github.com/Ariestar/sivtr/pull/569))
- *(deps)* update dependency @types/node to v26.6.7 ([#570](https://github.com/Ariestar/sivtr/pull/570))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261113.1 ([#562](https://github.com/Ariestar/sivtr/pull/562))
- *(deps)* update dependency @vscode/vsce to v4.1.1 ([#561](https://github.com/Ariestar/sivtr/pull/561))
- *(deps)* update dependency @playwright/test to v1.65.1 ([#565](https://github.com/Ariestar/sivtr/pull/565))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261112.1 ([#558](https://github.com/Ariestar/sivtr/pull/558))
- *(deps)* update dependency wrangler to v4.160.1 ([#556](https://github.com/Ariestar/sivtr/pull/556))
- *(deps)* update dependency @types/vscode to v1.146.0 ([#554](https://github.com/Ariestar/sivtr/pull/554))
- *(deps)* update rust crate rust-embed to v8.14.0 ([#553](https://github.com/Ariestar/sivtr/pull/553))
- *(deps)* update dependency vite to v8.3.8 ([#552](https://github.com/Ariestar/sivtr/pull/552))
- *(deps)* update rust crate zip to v9.5.1 ([#551](https://github.com/Ariestar/sivtr/pull/551))
- *(deps)* update dependency wrangler to v4.160.0 ([#549](https://github.com/Ariestar/sivtr/pull/549))
- *(deps)* update dependency wrangler to v4.159.0 ([#548](https://github.com/Ariestar/sivtr/pull/548))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261110.1 ([#546](https://github.com/Ariestar/sivtr/pull/546))
- *(deps)* update dependency marked to v18.2.0 ([#547](https://github.com/Ariestar/sivtr/pull/547))
- *(deps)* update dependency vite to v8.3.7 ([#544](https://github.com/Ariestar/sivtr/pull/544))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261109.1 ([#542](https://github.com/Ariestar/sivtr/pull/542))
- *(deps)* update rust crate uuid to v1.29.2 ([#541](https://github.com/Ariestar/sivtr/pull/541))
- *(deps)* update rust crate zip to v9.5.0 ([#543](https://github.com/Ariestar/sivtr/pull/543))
- *(deps)* update rust crate notify to v8.2.2 ([#540](https://github.com/Ariestar/sivtr/pull/540))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261108.1 ([#539](https://github.com/Ariestar/sivtr/pull/539))
- *(deps)* update rust crate zip to v9.4.2 ([#538](https://github.com/Ariestar/sivtr/pull/538))
- *(deps)* update rust crate uuid to v1.29.1 ([#535](https://github.com/Ariestar/sivtr/pull/535))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261107.1 ([#536](https://github.com/Ariestar/sivtr/pull/536))
- *(deps)* update rust crate toml to v1.2.1 ([#533](https://github.com/Ariestar/sivtr/pull/533))
- *(deps)* update rust crate zip to v9.4.1 ([#532](https://github.com/Ariestar/sivtr/pull/532))
- *(deps)* update rust crate rmcp to v3.9.0 ([#531](https://github.com/Ariestar/sivtr/pull/531))
- *(deps)* update rust crate flate2 to v1.1.11 ([#530](https://github.com/Ariestar/sivtr/pull/530))
- *(deps)* update dependency @playwright/test to v1.65.0 ([#529](https://github.com/Ariestar/sivtr/pull/529))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261106.1 ([#528](https://github.com/Ariestar/sivtr/pull/528))
- *(deps)* update dependency wrangler to v4.158.0 ([#527](https://github.com/Ariestar/sivtr/pull/527))
- *(deps)* update dependency vite to v8.3.6 ([#525](https://github.com/Ariestar/sivtr/pull/525))
- *(deps)* update dependency @types/vscode to v1.145.0 ([#524](https://github.com/Ariestar/sivtr/pull/524))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261104.1 ([#520](https://github.com/Ariestar/sivtr/pull/520))
- *(deps)* update rust crate toml to v1.2.0 ([#521](https://github.com/Ariestar/sivtr/pull/521))
- *(deps)* update dependency wrangler to v4.157.0 ([#519](https://github.com/Ariestar/sivtr/pull/519))
- *(deps)* update rust crate zip to v9.3.0 ([#518](https://github.com/Ariestar/sivtr/pull/518))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261103.1 ([#516](https://github.com/Ariestar/sivtr/pull/516))
- *(deps)* update dependency vitest to v5.1.0 ([#517](https://github.com/Ariestar/sivtr/pull/517))
- *(deps)* update rust crate zip to v9.2.3 ([#515](https://github.com/Ariestar/sivtr/pull/515))
- *(deps)* update dependency marked to v18.1.3 ([#512](https://github.com/Ariestar/sivtr/pull/512))
- *(deps)* update rust crate ureq to v3.5.1 ([#513](https://github.com/Ariestar/sivtr/pull/513))
- *(deps)* update dependency wrangler to v4.156.2 ([#510](https://github.com/Ariestar/sivtr/pull/510))
- *(deps)* update release-plz/action action to v0.5.148 ([#509](https://github.com/Ariestar/sivtr/pull/509))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261102.1 ([#506](https://github.com/Ariestar/sivtr/pull/506))
- *(deps)* update rust crate zip to v9.2.2 ([#505](https://github.com/Ariestar/sivtr/pull/505))
- *(deps)* update dependency wrangler to v4.156.1 ([#504](https://github.com/Ariestar/sivtr/pull/504))

## [0.8.3](https://github.com/Ariestar/sivtr/compare/v0.8.2...v0.8.3) - 2026-11-01

### Fixed

- *(deps)* update rust crate zip to v9 [security] ([#493](https://github.com/Ariestar/sivtr/pull/493))
- *(deps)* update dependency mermaid to v12 ([#309](https://github.com/Ariestar/sivtr/pull/309))
- *(tui)* follow terminal background on windows ([#322](https://github.com/Ariestar/sivtr/pull/322))
- *(deps)* update dependency @astrojs/starlight to v0.42.8 ([#499](https://github.com/Ariestar/sivtr/pull/499))
- *(deps)* update dependency astro to v7.4.4 ([#491](https://github.com/Ariestar/sivtr/pull/491))
- *(deps)* update astro monorepo ([#488](https://github.com/Ariestar/sivtr/pull/488))
- *(deps)* update rust crate rusqlite to 0.41 ([#472](https://github.com/Ariestar/sivtr/pull/472))
- *(deps)* update dependency @astrojs/starlight to v0.42.7 ([#469](https://github.com/Ariestar/sivtr/pull/469))
- *(deps)* update astro monorepo ([#459](https://github.com/Ariestar/sivtr/pull/459))
- *(deps)* update dependency astro to v7.4.1 ([#451](https://github.com/Ariestar/sivtr/pull/451))
- *(deps)* update astro monorepo ([#442](https://github.com/Ariestar/sivtr/pull/442))

### Other

- *(deps)* update dependency @types/node to v26.6.6 ([#484](https://github.com/Ariestar/sivtr/pull/484))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261101.1 ([#501](https://github.com/Ariestar/sivtr/pull/501))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261031.1 ([#500](https://github.com/Ariestar/sivtr/pull/500))
- *(deps)* update rust crate pulldown-cmark to v0.13.6 ([#498](https://github.com/Ariestar/sivtr/pull/498))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261030.1 ([#497](https://github.com/Ariestar/sivtr/pull/497))
- *(deps)* update dependency wrangler to v4.156.0 ([#496](https://github.com/Ariestar/sivtr/pull/496))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261029.1 ([#494](https://github.com/Ariestar/sivtr/pull/494))
- *(deps)* update dependency wrangler to v4.155.0 ([#495](https://github.com/Ariestar/sivtr/pull/495))
- *(deps)* update dependency @types/vscode to v1.144.0 ([#492](https://github.com/Ariestar/sivtr/pull/492))
- *(deps)* update dependency @vscode/vsce to v4.1.0 ([#489](https://github.com/Ariestar/sivtr/pull/489))
- *(deps)* update rust crate rusqlite to v0.41.1 ([#487](https://github.com/Ariestar/sivtr/pull/487))
- *(deps)* update dependency wrangler to v4.154.0 ([#483](https://github.com/Ariestar/sivtr/pull/483))
- *(deps)* update rust crate unicode-width to v0.2.3 ([#485](https://github.com/Ariestar/sivtr/pull/485))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261028.1 ([#486](https://github.com/Ariestar/sivtr/pull/486))
- *(deps)* update release-plz/action action to v0.5.147 ([#481](https://github.com/Ariestar/sivtr/pull/481))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261027.1 ([#479](https://github.com/Ariestar/sivtr/pull/479))
- *(deps)* update rust crate rmcp to v3.8.0 ([#480](https://github.com/Ariestar/sivtr/pull/480))
- *(deps)* update dependency marked to v18.1.2 ([#477](https://github.com/Ariestar/sivtr/pull/477))
- *(deps)* update dependency wrangler to v4.153.0 ([#478](https://github.com/Ariestar/sivtr/pull/478))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261026.1 ([#476](https://github.com/Ariestar/sivtr/pull/476))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261025.1 ([#475](https://github.com/Ariestar/sivtr/pull/475))
- *(deps)* update rust crate notify to v8.2.1 ([#474](https://github.com/Ariestar/sivtr/pull/474))
- *(deps)* update release-plz/action action to v0.5.146 ([#473](https://github.com/Ariestar/sivtr/pull/473))
- *(deps)* update rust crate similar to v3.2.1 ([#471](https://github.com/Ariestar/sivtr/pull/471))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261024.1 ([#470](https://github.com/Ariestar/sivtr/pull/470))
- *(deps)* update rust crate uuid to v1.29.0 ([#468](https://github.com/Ariestar/sivtr/pull/468))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261023.1 ([#466](https://github.com/Ariestar/sivtr/pull/466))
- *(deps)* update release-plz/action action to v0.5.145 ([#467](https://github.com/Ariestar/sivtr/pull/467))
- *(deps)* update rust crate rmcp to v3.7.0 ([#465](https://github.com/Ariestar/sivtr/pull/465))
- *(deps)* update dependency wrangler to v4.152.0 ([#464](https://github.com/Ariestar/sivtr/pull/464))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261022.1 ([#463](https://github.com/Ariestar/sivtr/pull/463))
- *(deps)* update rust crate pulldown-cmark to v0.13.5 ([#461](https://github.com/Ariestar/sivtr/pull/461))
- *(deps)* update rust crate tokio to v1.54.1 ([#462](https://github.com/Ariestar/sivtr/pull/462))
- *(deps)* update rust crate ureq to v3.5.0 ([#460](https://github.com/Ariestar/sivtr/pull/460))
- *(deps)* update rust crate iroh to v1.4.1 ([#458](https://github.com/Ariestar/sivtr/pull/458))
- *(deps)* update release-plz/action action to v0.5.144 ([#457](https://github.com/Ariestar/sivtr/pull/457))
- *(deps)* update dependency vite to v8.3.5 ([#456](https://github.com/Ariestar/sivtr/pull/456))
- *(deps)* update rust crate tokio to v1.54.0 ([#455](https://github.com/Ariestar/sivtr/pull/455))
- *(deps)* update rust crate rmcp to v3.6.0 ([#454](https://github.com/Ariestar/sivtr/pull/454))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261021.1 ([#453](https://github.com/Ariestar/sivtr/pull/453))
- *(deps)* update rust crate iroh to v1.4.0 ([#452](https://github.com/Ariestar/sivtr/pull/452))
- *(deps)* update release-plz/action action to v0.5.143 ([#450](https://github.com/Ariestar/sivtr/pull/450))
- *(deps)* update dependency wrangler to v4.151.3 ([#449](https://github.com/Ariestar/sivtr/pull/449))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261019.1 ([#448](https://github.com/Ariestar/sivtr/pull/448))
- *(deps)* update rust crate libc to v0.2.191 ([#446](https://github.com/Ariestar/sivtr/pull/446))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261018.1 ([#447](https://github.com/Ariestar/sivtr/pull/447))
- *(deps)* update dependency wrangler to v4.151.1 ([#445](https://github.com/Ariestar/sivtr/pull/445))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261016.1 ([#444](https://github.com/Ariestar/sivtr/pull/444))
- *(deps)* update dependency vitest to v5.0.5 ([#441](https://github.com/Ariestar/sivtr/pull/441))
- *(deps)* update rust crate arboard to v3.7.0 ([#440](https://github.com/Ariestar/sivtr/pull/440))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261015.1 ([#439](https://github.com/Ariestar/sivtr/pull/439))
- *(deps)* update dependency @playwright/test to v1.64.1 ([#438](https://github.com/Ariestar/sivtr/pull/438))
- *(deps)* update dependency wrangler to v4.151.0 ([#437](https://github.com/Ariestar/sivtr/pull/437))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261014.1 ([#436](https://github.com/Ariestar/sivtr/pull/436))
- *(deps)* update dependency wrangler to v4.150.0 ([#434](https://github.com/Ariestar/sivtr/pull/434))
- *(deps)* update rust crate tokio to v1.53.3 ([#435](https://github.com/Ariestar/sivtr/pull/435))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261013.1 ([#433](https://github.com/Ariestar/sivtr/pull/433))
- *(deps)* update rust crate sha2 to v0.11.1 ([#432](https://github.com/Ariestar/sivtr/pull/432))
- *(deps)* update rust crate schemars to v1.2.3 ([#431](https://github.com/Ariestar/sivtr/pull/431))
- *(deps)* update dependency marked to v18.1.1 ([#429](https://github.com/Ariestar/sivtr/pull/429))
- *(deps)* update release-plz/action action to v0.5.142 ([#430](https://github.com/Ariestar/sivtr/pull/430))
- *(deps)* update dependency dompurify to v3.4.17 ([#428](https://github.com/Ariestar/sivtr/pull/428))
- *(deps)* update dependency vitest to v5.0.4 ([#427](https://github.com/Ariestar/sivtr/pull/427))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261012.1 ([#426](https://github.com/Ariestar/sivtr/pull/426))
- *(deps)* update rust crate ruzstd to v0.9.1 ([#424](https://github.com/Ariestar/sivtr/pull/424))
- *(deps)* update rust crate serde_json to v1.0.154 ([#425](https://github.com/Ariestar/sivtr/pull/425))
- *(deps)* update rust crate serde_json to v1.0.152 ([#422](https://github.com/Ariestar/sivtr/pull/422))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261011.1 ([#423](https://github.com/Ariestar/sivtr/pull/423))
- *(deps)* update rust crate uuid to v1.28.0 ([#420](https://github.com/Ariestar/sivtr/pull/420))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261010.1 ([#419](https://github.com/Ariestar/sivtr/pull/419))
- *(deps)* update release-plz/action action to v0.5.141 ([#421](https://github.com/Ariestar/sivtr/pull/421))
- *(deps)* update dependency @types/node to v26.6.5 ([#418](https://github.com/Ariestar/sivtr/pull/418))
- *(deps)* update dependency @types/node to v24.19.2 ([#417](https://github.com/Ariestar/sivtr/pull/417))

## [0.8.2](https://github.com/Ariestar/sivtr/compare/v0.8.1...v0.8.2) - 2026-10-09

### Fixed

- *(deps)* update dependency astro to v7.3.8 ([#412](https://github.com/Ariestar/sivtr/pull/412))
- *(deps)* update dependency @astrojs/starlight to v0.42.6 ([#411](https://github.com/Ariestar/sivtr/pull/411))
- *(deps)* update dependency @astrojs/starlight to v0.42.5 ([#386](https://github.com/Ariestar/sivtr/pull/386))
- *(deps)* update astro monorepo ([#405](https://github.com/Ariestar/sivtr/pull/405))
- *(doctor)* detect shell hooks left behind by an older version ([#398](https://github.com/Ariestar/sivtr/pull/398))
- *(diagnostics)* route skipped-session warnings through the shared sink ([#397](https://github.com/Ariestar/sivtr/pull/397))
- *(show)* resolve part refs instead of returning an empty set ([#395](https://github.com/Ariestar/sivtr/pull/395))
- *(agents)* stop generic discovery from treating packages and config files as sessions ([#396](https://github.com/Ariestar/sivtr/pull/396))
- *(search)* prune superseded BM25 index cache files ([#394](https://github.com/Ariestar/sivtr/pull/394))

### Other

- *(deps)* update dependency @cloudflare/workers-types to v5.20261009.1 ([#415](https://github.com/Ariestar/sivtr/pull/415))
- *(deps)* update rust crate toml to v1.1.8 ([#414](https://github.com/Ariestar/sivtr/pull/414))
- *(deps)* update dependency wrangler to v4.149.0 ([#413](https://github.com/Ariestar/sivtr/pull/413))
- *(deps)* update dependency vite to v8.3.4 ([#410](https://github.com/Ariestar/sivtr/pull/410))
- *(deps)* update rust crate uuid to v1.27.0 ([#409](https://github.com/Ariestar/sivtr/pull/409))
- *(agents)* bring the module map and record model notes in line with the code ([#399](https://github.com/Ariestar/sivtr/pull/399))
- *(deps)* update rust crate rust-embed to v8.13.0 ([#408](https://github.com/Ariestar/sivtr/pull/408))
- *(deps)* update dependency wrangler to v4.146.0 ([#388](https://github.com/Ariestar/sivtr/pull/388))
- *(deps)* update dependency marked to v18.1.0 ([#407](https://github.com/Ariestar/sivtr/pull/407))
- *(deps)* update dependency @types/vscode to v1.140.0 ([#387](https://github.com/Ariestar/sivtr/pull/387))
- *(deps)* update dependency @playwright/test to v1.64.0 ([#406](https://github.com/Ariestar/sivtr/pull/406))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261002.1 ([#391](https://github.com/Ariestar/sivtr/pull/391))
- *(deps)* update rust crate libc to v0.2.190 ([#392](https://github.com/Ariestar/sivtr/pull/392))
- *(deps)* update rust crate toml to v1.1.7 ([#404](https://github.com/Ariestar/sivtr/pull/404))
- *(deps)* update rust crate tokio to v1.53.2 ([#403](https://github.com/Ariestar/sivtr/pull/403))
- *(deps)* update rust crate rmcp to v3.5.1 ([#401](https://github.com/Ariestar/sivtr/pull/401))
- *(deps)* update release-plz/action action to v0.5.140 ([#400](https://github.com/Ariestar/sivtr/pull/400))
- *(deps)* update dependency @types/node to v26.6.4 ([#390](https://github.com/Ariestar/sivtr/pull/390))
- *(deps)* update dependency vitest to v5.0.3 ([#383](https://github.com/Ariestar/sivtr/pull/383))
- *(deps)* update dependency vite to v8.3.2 ([#385](https://github.com/Ariestar/sivtr/pull/385))
- *(deps)* update dependency @types/node to v24.19.1 ([#389](https://github.com/Ariestar/sivtr/pull/389))
- *(deps)* update dependency @cloudflare/workers-types to v5.20261001.1 ([#384](https://github.com/Ariestar/sivtr/pull/384))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260930.1 ([#382](https://github.com/Ariestar/sivtr/pull/382))
- *(deps)* update dependency wrangler to v4.144.0 ([#379](https://github.com/Ariestar/sivtr/pull/379))
- *(deps)* update dependency wrangler to v4.143.1 ([#378](https://github.com/Ariestar/sivtr/pull/378))
- *(deps)* update rust crate iroh to v1.3.0 ([#376](https://github.com/Ariestar/sivtr/pull/376))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260929.1 ([#377](https://github.com/Ariestar/sivtr/pull/377))
- *(deps)* update dependency wrangler to v4.143.0 ([#375](https://github.com/Ariestar/sivtr/pull/375))
- *(deps)* update rust crate rmcp to v3.5.0 ([#374](https://github.com/Ariestar/sivtr/pull/374))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260928.1 ([#373](https://github.com/Ariestar/sivtr/pull/373))
- *(deps)* update dependency wrangler to v4.142.0 ([#372](https://github.com/Ariestar/sivtr/pull/372))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260927.1 ([#371](https://github.com/Ariestar/sivtr/pull/371))
- *(clippy)* fix lints reported by the current stable toolchain ([#393](https://github.com/Ariestar/sivtr/pull/393))

## [0.8.1](https://github.com/Ariestar/sivtr/compare/v0.8.0...v0.8.1) - 2026-09-26

### Fixed

- *(capture)* answer cursor queries in the pty proxy ([#370](https://github.com/Ariestar/sivtr/pull/370))
- *(deps)* update dependency astro to v7.3.5 ([#362](https://github.com/Ariestar/sivtr/pull/362))
- *(deps)* update dependency @astrojs/starlight to v0.42.4 ([#361](https://github.com/Ariestar/sivtr/pull/361))
- *(deps)* update astro monorepo ([#354](https://github.com/Ariestar/sivtr/pull/354))

### Other

- *(deps)* update dependency wrangler to v4.141.0 ([#369](https://github.com/Ariestar/sivtr/pull/369))
- *(deps)* update dependency @types/node to v24.19.0 ([#367](https://github.com/Ariestar/sivtr/pull/367))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260926.1 ([#368](https://github.com/Ariestar/sivtr/pull/368))
- *(deps)* update dependency @types/node to v26.6.3 ([#366](https://github.com/Ariestar/sivtr/pull/366))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260925.2 ([#364](https://github.com/Ariestar/sivtr/pull/364))
- *(deps)* update dependency vitest to v5.0.2 ([#365](https://github.com/Ariestar/sivtr/pull/365))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260925.1 ([#363](https://github.com/Ariestar/sivtr/pull/363))
- *(deps)* update dependency vite to v8.3.1 ([#360](https://github.com/Ariestar/sivtr/pull/360))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260924.1 ([#359](https://github.com/Ariestar/sivtr/pull/359))
- *(deps)* update dependency wrangler to v4.137.0 ([#358](https://github.com/Ariestar/sivtr/pull/358))
- *(deps)* update rust crate rmcp to v3.4.1 ([#357](https://github.com/Ariestar/sivtr/pull/357))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260923.1 ([#355](https://github.com/Ariestar/sivtr/pull/355))
- *(deps)* update dependency dompurify to v3.4.16 ([#356](https://github.com/Ariestar/sivtr/pull/356))

## [0.8.0](https://github.com/Ariestar/sivtr/compare/v0.7.1...v0.8.0) - 2026-09-22

### Added

- *(capture)* record commands through a pty proxy ([#334](https://github.com/Ariestar/sivtr/pull/334))
- *(agents)* support Command Code cmdc sessions ([#327](https://github.com/Ariestar/sivtr/pull/327))
- [**breaking**] use ~/.sivtr as the single home ([#145](https://github.com/Ariestar/sivtr/pull/145))
- *(diagnostics)* unified warning sink with TUI `!` overlay ([#281](https://github.com/Ariestar/sivtr/pull/281))
- *(archive)* [**breaking**] unify terminal and agent memory ([#276](https://github.com/Ariestar/sivtr/pull/276))
- *(web)* add local web UI and JSON API over the archive ([#275](https://github.com/Ariestar/sivtr/pull/275))
- *(archive)* unify sessions into one local store ([#274](https://github.com/Ariestar/sivtr/pull/274))

### Fixed

- *(deps)* update dependency @astrojs/starlight to v0.42.3 ([#351](https://github.com/Ariestar/sivtr/pull/351))
- *(share)* exclude unbound workspace sessions ([#347](https://github.com/Ariestar/sivtr/pull/347))
- *(deps)* update dependency @astrojs/starlight to v0.42.2 ([#336](https://github.com/Ariestar/sivtr/pull/336))
- *(deps)* update dependency astro to v7.3.3 ([#329](https://github.com/Ariestar/sivtr/pull/329))
- *(deps)* update dependency @astrojs/starlight to v0.42.1 ([#321](https://github.com/Ariestar/sivtr/pull/321))
- *(deps)* update astro monorepo ([#291](https://github.com/Ariestar/sivtr/pull/291))
- *(deps)* update rust crate dirs to v7 ([#268](https://github.com/Ariestar/sivtr/pull/268))
- *(deps)* update dependency @astrojs/mdx to v8 ([#248](https://github.com/Ariestar/sivtr/pull/248))
- *(agents)* filter injected user envelopes at the shared block funnel ([#283](https://github.com/Ariestar/sivtr/pull/283))
- *(deps)* update dependency astro to v7.3.1 ([#262](https://github.com/Ariestar/sivtr/pull/262))
- *(deps)* update dependency @astrojs/starlight to v0.42.0 ([#259](https://github.com/Ariestar/sivtr/pull/259))
- *(deps)* update dependency @astrojs/starlight to v0.41.11 ([#253](https://github.com/Ariestar/sivtr/pull/253))
- *(deps)* update dependency astro to v7.2.10 ([#247](https://github.com/Ariestar/sivtr/pull/247))
- *(cursor)* parse composer role/message transcript envelopes ([#252](https://github.com/Ariestar/sivtr/pull/252))
- *(archive)* single-flight freshness gate + fail-open readers ([#280](https://github.com/Ariestar/sivtr/pull/280))

### Other

- remove local web UI + JSON API ([#275](https://github.com/Ariestar/sivtr/pull/275)), focus on TUI ([#294](https://github.com/Ariestar/sivtr/pull/294))
- *(deps)* update rust crate rmcp to v3.4.0 ([#326](https://github.com/Ariestar/sivtr/pull/326))
- *(deps)* update dependency wrangler to v4.136.3 ([#350](https://github.com/Ariestar/sivtr/pull/350))
- *(deps)* update dependency marked to v18.0.14 ([#348](https://github.com/Ariestar/sivtr/pull/348))
- *(deps)* update dependency wrangler to v4.136.2 ([#349](https://github.com/Ariestar/sivtr/pull/349))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260922.1 ([#346](https://github.com/Ariestar/sivtr/pull/346))
- *(deps)* update dependency wrangler to v4.136.1 ([#345](https://github.com/Ariestar/sivtr/pull/345))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260921.1 ([#344](https://github.com/Ariestar/sivtr/pull/344))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260920.1 ([#342](https://github.com/Ariestar/sivtr/pull/342))
- *(deps)* update release-plz/action action to v0.5.139 ([#341](https://github.com/Ariestar/sivtr/pull/341))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260919.1 ([#340](https://github.com/Ariestar/sivtr/pull/340))
- *(deps)* update dependency @types/node to v24.13.6 ([#338](https://github.com/Ariestar/sivtr/pull/338))
- *(deps)* update dependency @types/node to v26.6.2 ([#339](https://github.com/Ariestar/sivtr/pull/339))
- *(deps)* update dependency wrangler to v4.135.0 ([#337](https://github.com/Ariestar/sivtr/pull/337))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260918.1 ([#335](https://github.com/Ariestar/sivtr/pull/335))
- *(deps)* update dependency wrangler to v4.134.0 ([#333](https://github.com/Ariestar/sivtr/pull/333))
- *(deps)* update release-plz/action action to v0.5.138 ([#332](https://github.com/Ariestar/sivtr/pull/332))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260917.1 ([#331](https://github.com/Ariestar/sivtr/pull/331))
- *(deps)* update dependency wrangler to v4.133.0 ([#330](https://github.com/Ariestar/sivtr/pull/330))
- *(deps)* update dependency @types/vscode to v1.138.0 ([#328](https://github.com/Ariestar/sivtr/pull/328))
- *(deps)* update dependency wrangler to v4.132.0 ([#325](https://github.com/Ariestar/sivtr/pull/325))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260916.1 ([#323](https://github.com/Ariestar/sivtr/pull/323))
- *(deps)* update dependency @types/node to v26.6.1 ([#324](https://github.com/Ariestar/sivtr/pull/324))
- *(deps)* update dependency @types/node to v24.13.5 ([#320](https://github.com/Ariestar/sivtr/pull/320))
- *(mcp)* verify cited session recovery ([#306](https://github.com/Ariestar/sivtr/pull/306))
- *(deps)* update dependency vitest to v5.0.1 ([#319](https://github.com/Ariestar/sivtr/pull/319))
- *(deps)* update dependency @vscode/vsce to v4 ([#317](https://github.com/Ariestar/sivtr/pull/317))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260915.1 ([#318](https://github.com/Ariestar/sivtr/pull/318))
- *(deps)* update rust crate clap to v4.6.7 ([#316](https://github.com/Ariestar/sivtr/pull/316))
- *(deps)* update dependency wrangler to v4.131.2 ([#315](https://github.com/Ariestar/sivtr/pull/315))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260914.1 ([#314](https://github.com/Ariestar/sivtr/pull/314))
- *(deps)* update release-plz/action action to v0.5.137 ([#313](https://github.com/Ariestar/sivtr/pull/313))
- *(deps)* update rust crate ureq to v3.4.2 ([#312](https://github.com/Ariestar/sivtr/pull/312))
- *(deps)* update dependency marked to v18.0.13 ([#311](https://github.com/Ariestar/sivtr/pull/311))
- *(deps)* update dependency wrangler to v4.131.1 ([#310](https://github.com/Ariestar/sivtr/pull/310))
- *(deps)* update rust crate rmcp to v3.3.0 ([#308](https://github.com/Ariestar/sivtr/pull/308))
- *(deps)* update rust crate iroh to v1.2.0 ([#307](https://github.com/Ariestar/sivtr/pull/307))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260911.1 ([#304](https://github.com/Ariestar/sivtr/pull/304))
- *(deps)* update dependency wrangler to v4.131.0 ([#305](https://github.com/Ariestar/sivtr/pull/305))
- *(deps)* update dependency vite to v8.3.0 ([#303](https://github.com/Ariestar/sivtr/pull/303))
- *(deps)* update rust crate toml to v1.1.6 ([#302](https://github.com/Ariestar/sivtr/pull/302))
- *(deps)* update dependency @types/vscode to v1.137.0 ([#301](https://github.com/Ariestar/sivtr/pull/301))
- *(deps)* update release-plz/action action to v0.5.136 ([#300](https://github.com/Ariestar/sivtr/pull/300))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260910.1 ([#299](https://github.com/Ariestar/sivtr/pull/299))
- *(deps)* update rust crate uuid to v1.26.1 ([#298](https://github.com/Ariestar/sivtr/pull/298))
- *(deps)* update dependency @types/node to v26.5.1 ([#297](https://github.com/Ariestar/sivtr/pull/297))
- *(deps)* update dependency @types/node to v24.13.4 ([#296](https://github.com/Ariestar/sivtr/pull/296))
- *(deps)* update release-plz/action action to v0.5.135 ([#295](https://github.com/Ariestar/sivtr/pull/295))
- *(deps)* update release-plz/action action to v0.5.134 ([#293](https://github.com/Ariestar/sivtr/pull/293))
- *(deps)* update dependency wrangler to v4.130.0 ([#292](https://github.com/Ariestar/sivtr/pull/292))
- *(deps)* update dependency vitest to v5 ([#264](https://github.com/Ariestar/sivtr/pull/264))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260908.1 ([#289](https://github.com/Ariestar/sivtr/pull/289))
- *(tui)* unify content colors by part kind ([#282](https://github.com/Ariestar/sivtr/pull/282))
- *(record)* derive kind from WorkRef, delete denormalized kind+source ([#279](https://github.com/Ariestar/sivtr/pull/279))
- [**breaking**] replace WorkPartData with two-body WorkPart model ([#278](https://github.com/Ariestar/sivtr/pull/278))
- [**breaking**] replace WorkPartData with two-body WorkPart model ([#284](https://github.com/Ariestar/sivtr/pull/284))
- *(deps)* update dependency wrangler to v4.129.1 ([#287](https://github.com/Ariestar/sivtr/pull/287))
- *(deps)* update dependency @types/node to v26.5.0 ([#288](https://github.com/Ariestar/sivtr/pull/288))
- *(deps)* update dependency marked to v18.0.12 ([#286](https://github.com/Ariestar/sivtr/pull/286))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260907.1 ([#273](https://github.com/Ariestar/sivtr/pull/273))
- *(deps)* update rust crate ureq to v3.4.1 ([#272](https://github.com/Ariestar/sivtr/pull/272))
- *(deps)* update dependency dompurify to v3.4.15 ([#271](https://github.com/Ariestar/sivtr/pull/271))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260906.1 ([#270](https://github.com/Ariestar/sivtr/pull/270))
- *(deps)* update release-plz/action action to v0.5.133 ([#269](https://github.com/Ariestar/sivtr/pull/269))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260905.1 ([#267](https://github.com/Ariestar/sivtr/pull/267))
- *(deps)* update dependency @playwright/test to v1.63.0 ([#266](https://github.com/Ariestar/sivtr/pull/266))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260904.1 ([#265](https://github.com/Ariestar/sivtr/pull/265))
- *(deps)* update dependency wrangler to v4.129.0 ([#263](https://github.com/Ariestar/sivtr/pull/263))
- *(deps)* update release-plz/action action to v0.5.132 ([#261](https://github.com/Ariestar/sivtr/pull/261))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260903.1 ([#260](https://github.com/Ariestar/sivtr/pull/260))
- *(deps)* update dependency @types/vscode to v1.136.0 ([#258](https://github.com/Ariestar/sivtr/pull/258))
- *(deps)* update rust crate toml to v1.1.5 ([#257](https://github.com/Ariestar/sivtr/pull/257))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260902.1 ([#256](https://github.com/Ariestar/sivtr/pull/256))
- *(deps)* update dependency @types/node to v26.4.1 ([#255](https://github.com/Ariestar/sivtr/pull/255))
- *(deps)* update dependency wrangler to v4.128.0 ([#254](https://github.com/Ariestar/sivtr/pull/254))
- *(deps)* update rust crate rmcp to v3.2.0 ([#251](https://github.com/Ariestar/sivtr/pull/251))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260901.1 ([#250](https://github.com/Ariestar/sivtr/pull/250))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260831.1 ([#246](https://github.com/Ariestar/sivtr/pull/246))

## [0.7.1](https://github.com/Ariestar/sivtr/compare/v0.7.0...v0.7.1) - 2026-08-30

### Fixed

- *(update)* allow larger release archives ([#240](https://github.com/Ariestar/sivtr/pull/240))

### Other

- *(deps)* update dependency @cloudflare/workers-types to v5.20260830.1 ([#242](https://github.com/Ariestar/sivtr/pull/242))

## [0.7.0](https://github.com/Ariestar/sivtr/compare/v0.6.0...v0.7.0) - 2026-08-29

### Added

- *(browse)* 发布选择支持有效期浮板与直链生成 ([#207](https://github.com/Ariestar/sivtr/pull/207))
- *(publish)* [**breaking**] 重提加密浏览器发布与有效期后端支持 ([#205](https://github.com/Ariestar/sivtr/pull/205))
- *(browse)* walk cursor across dialogues ([#213](https://github.com/Ariestar/sivtr/pull/213))
- *(agents)* add ZCode agent provider ([#191](https://github.com/Ariestar/sivtr/pull/191))

### Fixed

- *(publish)* resolve review follow-ups ([#238](https://github.com/Ariestar/sivtr/pull/238))
- *(deps)* update dependency marked to v18 ([#239](https://github.com/Ariestar/sivtr/pull/239))
- *(deps)* update rust crate aes-gcm to 0.11 ([#232](https://github.com/Ariestar/sivtr/pull/232))
- *(deps)* update dependency @astrojs/starlight to v0.41.10 ([#234](https://github.com/Ariestar/sivtr/pull/234))
- *(deps)* update dependency @astrojs/starlight to v0.41.10 ([#227](https://github.com/Ariestar/sivtr/pull/227))
- *(deps)* update dependency astro to v7.2.9 ([#225](https://github.com/Ariestar/sivtr/pull/225))
- *(deps)* update dependency astro to v7.2.8 ([#216](https://github.com/Ariestar/sivtr/pull/216))
- *(deps)* update dependency astro to v7.2.7 ([#202](https://github.com/Ariestar/sivtr/pull/202))
- *(deps)* update dependency @astrojs/starlight to v0.41.9 ([#200](https://github.com/Ariestar/sivtr/pull/200))
- *(deps)* update dependency @astrojs/starlight to v0.41.8 ([#197](https://github.com/Ariestar/sivtr/pull/197))
- *(update)* fetch latest release via redirect ([#195](https://github.com/Ariestar/sivtr/pull/195))
- *(deps)* update astro monorepo ([#196](https://github.com/Ariestar/sivtr/pull/196))
- *(search)* keep metadata-only records in browse queries ([#190](https://github.com/Ariestar/sivtr/pull/190))

### Other

- *(deps)* update dependency vitest to v4 ([#237](https://github.com/Ariestar/sivtr/pull/237))
- *(deps)* update dependency vite to v8 ([#236](https://github.com/Ariestar/sivtr/pull/236))
- *(deps)* update dependency typescript to v7 ([#235](https://github.com/Ariestar/sivtr/pull/235))
- *(deps)* update actions/setup-node action to v7 ([#233](https://github.com/Ariestar/sivtr/pull/233))
- *(deps)* update dependency wrangler to v4.127.1 ([#229](https://github.com/Ariestar/sivtr/pull/229))
- *(deps)* update dependency @cloudflare/workers-types to v5.20260829.1 ([#228](https://github.com/Ariestar/sivtr/pull/228))
- *(workset)* validate selection pipeline ([#224](https://github.com/Ariestar/sivtr/pull/224))
- *(browse)* finalize pane state ([#223](https://github.com/Ariestar/sivtr/pull/223))
- *(browse)* unify selection projections ([#222](https://github.com/Ariestar/sivtr/pull/222))
- *(browse)* integrate workset selection ([#214](https://github.com/Ariestar/sivtr/pull/214))
- *(workset)* preserve anchor granularity ([#212](https://github.com/Ariestar/sivtr/pull/212))
- *(copy)* resolve copied dialogues once ([#211](https://github.com/Ariestar/sivtr/pull/211))
- *(browse)* centralize pane state and navigation ([#210](https://github.com/Ariestar/sivtr/pull/210))
- *(browse)* unify selection semantics ([#209](https://github.com/Ariestar/sivtr/pull/209))
- *(browse)* unify content block coordinates ([#208](https://github.com/Ariestar/sivtr/pull/208))
- *(deps)* update rust crate flate2 to v1.1.10 ([#226](https://github.com/Ariestar/sivtr/pull/226))
- *(deps)* update rust crate uuid to v1.26.0 ([#218](https://github.com/Ariestar/sivtr/pull/218))
- *(deps)* update dependency @types/node to v26.4.0 ([#217](https://github.com/Ariestar/sivtr/pull/217))
- *(deps)* update rust crate iroh to v1.1.0 ([#201](https://github.com/Ariestar/sivtr/pull/201))
- *(deps)* update dependency @types/node to v26.3.0 ([#198](https://github.com/Ariestar/sivtr/pull/198))
- *(deps)* update rust crate uuid to v1.25.0 ([#193](https://github.com/Ariestar/sivtr/pull/193))
- *(search)* unify query routing into a single pipeline ([#189](https://github.com/Ariestar/sivtr/pull/189))
- document single-track release cadence (PATCH prompt, MINOR batched) ([#188](https://github.com/Ariestar/sivtr/pull/188))

## [0.6.0](https://github.com/Ariestar/sivtr/compare/v0.5.1...v0.6.0) - 2026-08-20

### Added

- *(search)* unify terminal and agent sources behind a SessionSource trait ([#180](https://github.com/Ariestar/sivtr/pull/180))
- *(search)* incremental listing cache and light/full session views ([#179](https://github.com/Ariestar/sivtr/pull/179))
- *(search)* weight agent dialogue content over tool output ([#175](https://github.com/Ariestar/sivtr/pull/175))
- *(search)* add all: scope for unified cross-origin retrieval ([#174](https://github.com/Ariestar/sivtr/pull/174))

### Fixed

- *(search)* cap all searches at 5 results by default ([#170](https://github.com/Ariestar/sivtr/pull/170))
- *(release)* trigger release.yml on tag push and gate version bumps ([#169](https://github.com/Ariestar/sivtr/pull/169))
- *(deps)* update astro monorepo ([#168](https://github.com/Ariestar/sivtr/pull/168))
- *(deps)* update astro monorepo ([#171](https://github.com/Ariestar/sivtr/pull/171))

### Other

- *(deps)* update rust crate rmcp to v3.1.4 ([#173](https://github.com/Ariestar/sivtr/pull/173))
- *(deps)* update dependency @types/vscode to v1.134.0 ([#172](https://github.com/Ariestar/sivtr/pull/172))
- *(search)* reuse cached BM25 indexes across processes ([#178](https://github.com/Ariestar/sivtr/pull/178))
- codify per-change branch and commit workflow ([#177](https://github.com/Ariestar/sivtr/pull/177))
- gitignore agent eval snapshots ([#176](https://github.com/Ariestar/sivtr/pull/176))
- sync skills provider list and release token note ([#167](https://github.com/Ariestar/sivtr/pull/167))
- *(zh-cn)* mirror reference and usage alignment ([#166](https://github.com/Ariestar/sivtr/pull/166))
- *(usage)* align usage guides with v0.5 features ([#165](https://github.com/Ariestar/sivtr/pull/165))
- *(reference)* align CLI, config, and keybindings with v0.5 ([#164](https://github.com/Ariestar/sivtr/pull/164))
- *(readme)* align README with v0.5 features ([#163](https://github.com/Ariestar/sivtr/pull/163))
- *(browse)* lay out content from blocks once ([#152](https://github.com/Ariestar/sivtr/pull/152))
- *(browse)* fetch session meta at ceiling once ([#151](https://github.com/Ariestar/sivtr/pull/151))
- *(browse)* cap concurrent session-body parses ([#150](https://github.com/Ariestar/sivtr/pull/150))
- *(browse)* drop session bodies that arrive after scroll-away ([#149](https://github.com/Ariestar/sivtr/pull/149))
- *(deps)* bump h2 to 0.4.16 ([#161](https://github.com/Ariestar/sivtr/pull/161))
- *(release)* keep GITHUB_TOKEN for git author alongside release PAT ([#160](https://github.com/Ariestar/sivtr/pull/160))

## [0.5.1](https://github.com/Ariestar/sivtr/compare/v0.5.0...v0.5.1) - 2026-08-18

### Other

- *(deps)* update actions/checkout action to v7 ([#155](https://github.com/Ariestar/sivtr/pull/155))
- *(release)* push release tag with a PAT so release.yml triggers ([#158](https://github.com/Ariestar/sivtr/pull/158))

## [0.5.0](https://github.com/Ariestar/sivtr/compare/v0.4.1...v0.5.0) - 2026-08-18

### Added

- *(tui)* unify selection highlight across panes
- *(tui)* page selected dialogues in content with J/K
- *(tui)* align edit previews with a real line diff
- *(tui)* GitHub-style code gutters and structured read/search results
- *(core)* carry read start line as generic block metadata
- *(tui)* replace content line numbers with selectable dialogue dots
- *(tui)* render tool calls with per-tool names and \$/ > formats
- *(tui)* fold mixed-kind structure runs with two-level expansion
- *(tui)* fold same-kind structure runs into kind xN blocks
- *(tui)* mark list selection with dots only, always visible
- *(tui)* gray full-width block highlight and double-click fold
- *(tui)* make every workpart a foldable block with list-style cursor
- *(tui)* highlight the clicked structure block in content
- *(tui)* group tool calls with results and show descriptions
- *(tui)* click a structure tag to expand its block in read mode
- *(tui)* color unified-diff lines inside code blocks
- *(tui)* configurable theme with light/dark and truecolor detection
- *(remote)* rename groups (owner-only, propagated via roster sync) ([#98](https://github.com/Ariestar/sivtr/pull/98))
- *(remote)* add group mode for multi-device memory sharing ([#70](https://github.com/Ariestar/sivtr/pull/70))
- *(tui)* enable bracketed paste for text inputs ([#77](https://github.com/Ariestar/sivtr/pull/77))
- *(tui)* restore terminal state before panics are reported ([#73](https://github.com/Ariestar/sivtr/pull/73))
- *(agents)* add Qoder-CN provider, align Qoder MCP config
- *(agents)* add Gemini CLI, Goose, and Qwen Code providers ([#104](https://github.com/Ariestar/sivtr/pull/104))
- *(core)* parse codex custom tool call events

### Fixed

- restore SlidingPane is_empty for clippy
- *(tui)* carry collapse review fixes into segment-based folding
- *(remote)* surface daemon cleanup failures and shell exit
- *(tui)* ansi focus contrast and copy hints
- *(tui)* saturate gutter line numbers and range math
- *(tui)* bound range spans and toggle anchors
- *(tui)* keep block marks across folds and blank halves
- *(browse)* copy and mark the displayed dialogue
- *(browse)* sort dialogues newest first
- *(tui)* only select content on a real drag, not on a click
- *(tui)* show the current position in a pane's bottom-right corner
- *(tui)* keep block marks single-dialogue under multi-select
- *(tui)* footer shows hotkeys only, no mode or ref status
- *(tui)* copy the block under the cursor, run members included
- *(tui)* mark content blocks with space like list rows
- *(tui)* pair interleaved parallel tool calls by call id
- *(tui)* cache content layout so wheel scroll stays responsive
- *(tui)* smooth wheel scroll under the cursor and hide cursor on click
- *(tui)* deepen the focus veil to slate-900
- *(tui)* lighten the focus gray to slate-300
- *(tui)* lighten the focus highlight to a faint gray
- *(tui)* soften the focus highlight to a light gray tint
- *(tui)* tighten structure markers and block folding edges
- *(tui)* click any part of a structure block to collapse it
- *(tui)* wheel scroll and click hit-test offsets
- *(tui)* unify body foreground across lists and content
- *(tui)* accept only canonical hunk headers at column 0
- *(tui)* validate unified-diff markers before diff coloring
- *(tui)* render structure markers and fold summaries in gray
- *(tui)* drop appearance detection failure latch
- *(tui)* address theme review feedback
- *(tui)* finish light theme support
- *(tui)* keep the ANSI fallback for forced light/dark themes
- *(tui)* route the body-failure marker through the theme palette
- *(tui)* light/dark ANSI palettes and reject misspelled theme keys
- *(tui)* route provider colors through the palette; tighten light detection
- *(deps)* update dependency astro to v7.2.2 ([#138](https://github.com/Ariestar/sivtr/pull/138))
- *(tui)* hide the cursor outside typing and selection modes ([#79](https://github.com/Ariestar/sivtr/pull/79))
- *(tui)* catch panics, restore the terminal, and report ([#78](https://github.com/Ariestar/sivtr/pull/78))
- *(deps)* update dependency astro to v7.2.1 ([#132](https://github.com/Ariestar/sivtr/pull/132))
- *(deps)* update dependency astro to v7.2.0 ([#112](https://github.com/Ariestar/sivtr/pull/112))
- *(codex)* make watch exports incremental ([#84](https://github.com/Ariestar/sivtr/pull/84))
- *(deps)* update dependency astro to v7 ([#65](https://github.com/Ariestar/sivtr/pull/65))
- *(core)* extract tool results faithfully from raw output
- *(core)* normalize opencode MCP tool names as server:tool
- *(core)* recover complete grok sessions from the ACP stream
- *(core)* tolerate corrupt grok session files and seed record times
- *(core)* backfill tool names onto results and pair by call id

### Other

- *(deps)* update rust crate rmcp to v3.1.3 ([#156](https://github.com/Ariestar/sivtr/pull/156))
- adopt release-plz and PR-gated CI ([#154](https://github.com/Ariestar/sivtr/pull/154))
- *(deps)* update rust crate similar to v3.2.0 ([#148](https://github.com/Ariestar/sivtr/pull/148))
- Merge pull request #146 from Ariestar/renovate/dark-light-3.x
- Merge remote-tracking branch 'origin/main' into feat/dsh-provider
- drop origin aliases and silent fallbacks
- rustfmt TUI terminal hint
- Merge remote-tracking branch 'origin/main' into feat/provider-t1
- Merge remote-tracking branch 'origin/main' into feat/provider-t1
- cut dead config sections and duplicate provider helpers
- expect with context in session tests
- *(tui)* single width source for content text
- *(init)* share shell path lookup helper
- *(remote)* dedupe daemon info removal
- *(tui)* share one truncate_chars across panes
- *(browse)* dedupe mask reads and content hit-test
- *(browse)* unify range select across list panes
- *(tui)* drop duplicated focus-style comment
- *(tui)* unify current-row and position rendering across panes
- *(tui)* drop unused WorkspaceCopyParts::block field
- *(core)* drop unreachable text primitives and unused thiserror dep
- *(tui)* categorize tool display by command/read/search/edit/web
- *(tui)* drop redundant helpers from the audit
- unify _with pairs and prompt fork
- remove dead _with/extension wrappers
- defer the changelog entry to release time
- apply rustfmt
- *(tui)* merge _expanded wrappers into single io-texts functions
- *(tui)* fold structure blocks to tags in read mode
- *(tui)* fold agent colors into one exhaustive table
- *(tui)* drop the reset_workspace_search_state pass-through wrapper
- *(deps)* update rust crate uuid to v1.24.1 ([#140](https://github.com/Ariestar/sivtr/pull/140))
- *(remote)* harden group roster convergence ([#101](https://github.com/Ariestar/sivtr/pull/101))
- *(remote)* split the group domain out of the daemon monolith ([#100](https://github.com/Ariestar/sivtr/pull/100))
- *(tui)* name background loader threads and surface spawn failures ([#81](https://github.com/Ariestar/sivtr/pull/81))
- *(tui)* drop assert!/expect from production paths ([#80](https://github.com/Ariestar/sivtr/pull/80))
- *(tui)* cache dialogue projection and honor held-key repeat ([#76](https://github.com/Ariestar/sivtr/pull/76))
- *(tui)* dedupe per-frame content layout work ([#75](https://github.com/Ariestar/sivtr/pull/75))
- *(tui)* skip redraw when idle and block on input ([#74](https://github.com/Ariestar/sivtr/pull/74))
- *(deps)* update actions/github-script action to v9 ([#123](https://github.com/Ariestar/sivtr/pull/123))
- *(deps)* update rust crate ureq to v3.4.0 ([#122](https://github.com/Ariestar/sivtr/pull/122))
- *(deps)* update dependency rust to 1.97 ([#121](https://github.com/Ariestar/sivtr/pull/121))
- *(deps)* update rust crate thiserror to v2.0.20 ([#120](https://github.com/Ariestar/sivtr/pull/120))
- *(deps)* update rust crate rusqlite to v0.40.2 ([#119](https://github.com/Ariestar/sivtr/pull/119))
- add AGENT.md
- *(deps)* update rust crate clap to v4.6.6 ([#115](https://github.com/Ariestar/sivtr/pull/115))
- *(deps)* update rust crate rmcp to v3.1.2 ([#116](https://github.com/Ariestar/sivtr/pull/116))
- *(deps)* update dependency @types/vscode to v1.125.0 ([#111](https://github.com/Ariestar/sivtr/pull/111))
- *(deps)* update dependency @types/node to v26 ([#113](https://github.com/Ariestar/sivtr/pull/113))
- *(renovate)* enable vulnerability alerts
- *(renovate)* opt out of dependency dashboard approval
- *(deps)* update rust crate similar to v3.1.2 ([#108](https://github.com/Ariestar/sivtr/pull/108))
- *(deps)* update dependency @types/node to v20.19.43 ([#110](https://github.com/Ariestar/sivtr/pull/110))
- *(deps)* update rust crate toml to v1.1.4 ([#109](https://github.com/Ariestar/sivtr/pull/109))
- *(deps)* update rust crate base64 to v0.23.1 ([#106](https://github.com/Ariestar/sivtr/pull/106))
- *(deps)* update dependency @vscode/vsce to v3.9.2 ([#105](https://github.com/Ariestar/sivtr/pull/105))
- add PayPal as a sponsor option
- *(ai-review)* drop unsupported -r flag on gh api --jq
- *(ai-review)* set GH_TOKEN for gh api steps
- optimize release profile for TUI startup and size ([#71](https://github.com/Ariestar/sivtr/pull/71))
- *(renovate)* auto-merge patch and minor dependency updates ([#88](https://github.com/Ariestar/sivtr/pull/88))
- AI-powered pull request review (provider-agnostic LLM) ([#97](https://github.com/Ariestar/sivtr/pull/97))
- Fix typo in README.md description ([#69](https://github.com/Ariestar/sivtr/pull/69))
- *(core)* drop unused CopyConfig prompt_values
- *(config)* cover theme TOML round-trip and typo rejection

## [0.4.1] - 2026-08-05

Full notes: [changelogs/0.4.1.md](changelogs/0.4.1.md)

## [0.4.0] - 2026-08-04

Full notes: [changelogs/0.4.0.md](changelogs/0.4.0.md)

## [0.3.0] - 2026-07-21

Full notes: [changelogs/0.3.0.md](changelogs/0.3.0.md)

## [0.2.6] - 2026-07-13

Full notes: [changelogs/0.2.6.md](changelogs/0.2.6.md)

## [0.2.5] - 2026-07-12

Full notes: [changelogs/0.2.5.md](changelogs/0.2.5.md)

## [0.2.4] - 2026-06-10

Full notes: [changelogs/0.2.4.md](changelogs/0.2.4.md)

## [0.2.3] - 2026-05-28

Full notes: [changelogs/0.2.3.md](changelogs/0.2.3.md)

## [0.1.3] - 2026-05-20

Full notes: [changelogs/0.1.3.md](changelogs/0.1.3.md)

## [0.1.2] - 2026-05-02

Full notes: [changelogs/0.1.2.md](changelogs/0.1.2.md)

## [0.1.1] - 2026-05-01

Full notes: [changelogs/0.1.1.md](changelogs/0.1.1.md)

## [0.1.0] - 2026-04-28

Full notes: [changelogs/0.1.0.md](changelogs/0.1.0.md)