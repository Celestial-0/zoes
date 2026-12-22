# Zoes Design implementation plan

Desktop and pocketd · 2026-12-19 · reviewed against `origin/main` at `56fbbf73fa2c642f70cad8454476c60672a38f1d`

**Start with the library and folders.** Ship a useful first slice in which an owner can save an existing chat artifact, organize designs across projects, reopen them after restart and export the original HTML. Then add the editable pane and agent review loop. Local use stays free. Paid team use through Zoes Cloud is a later product milestone, and v1 must leave its data path open (§10).

**Visual reference** · [Approved interactive prototype](../../.ui-review/prototypes/zoes-design.html) · [Zoes interaction rules](../DESIGN.md) · [Desktop layout ADR](../adr/0003-desktop-code-layout.md) · [Project vocabulary](../../CONTEXT.md) · [Repository instructions](../../CLAUDE.md)

The reference is a standalone file. Include it with this plan when handing the work to another checkout. Its SHA-256 at handoff is `6b64778567f1b74d93fb4c6ea5f8737143508ff04f796751a182a7c7fefe8ac4`. Open it locally. The embedded fonts, image and sample designs make it self-contained. Read the named sections instead of feeding the entire base64 payload into model context.

## 1. Instructions for Claude

1. Fetch upstream, compare the worktree with the current base and read the links above. Check the file map below against the checkout. Preserve unrelated changes. Record which parts already exist before adding new types or services.
2. Run the reference walkthrough in §3. Capture the current native screens before editing. Work from the **last** folder-enabled prototype. The earlier standalone light mockup and the three-column library are superseded.
3. Make one task per milestone in §11. Work in dependency order. Each slice includes tests and a visible result. If asked for folder management only, complete M0–M3, including the minimal artifact ingest and reopen path. If asked for local v1, continue through M6. Keep §10 out of the local rollout.
4. Match the product decisions in §2. The schema, capability names, limits, file names for new modules and failure policies below are proposed implementation defaults. Adapt them to existing conventions if upstream has moved. Document substantive departures and why.
5. Keep the native shell and reuse existing components. The HTML file is a visual and interaction reference. Do not ship it as the app, mount the whole prototype in a browser tab, seed sample data on startup or create a second composer, project registry, browser driver or agent runtime.
6. Report each completed slice with affected paths, tests actually run, native captures, known gaps and the next acceptance test. Do not claim a visual pass from compilation, DOM simulation or the reference alone. Follow the user's instructions for commits, pushes and PRs.

## 2. Decisions and boundaries

| Decision | Consequence |
| --- | --- |
| Zoes owns designs locally | The local pocketd is authoritative. The library works offline without a cloud account, subscription or repository changes. |
| A design belongs to one project | Use the daemon's stable project ID. A worktree, branch, terminal, chat, project name or source path can change without changing design identity. |
| Folders span projects | One library per owning daemon. A folder can mix projects on that daemon. Each design is in zero or one folder. Moving changes organization only. |
| HTML is the editable artifact | Keep actual HTML/CSS and supported JS. A user can export a standalone file. Use element targeting, visual review and a live pointer from the canvas concept. No custom layer forest or parallel CSS engine. |
| Three routes reach the same design | Global Design page, project Designs row and chat artifact card. All resolve the same ID and current revision. |
| Native Zoes workspace | Retain the rail, machine selector, Threads, grouped Projects, tabs, chat transcript and composer. The editor occupies a resizable pane next to chat. |
| Compact library | Small previews, named folders, project metadata, multi-project filtering, selection, drag and drop, folder moves and safe deletion. |
| Visible agent activity | The pointer follows actual work on a specific element. The prototype's looping demo, hard-coded Codex text and sample verdicts are fixtures. |
| Free local, paid team later | Everything in v1 works locally with no account. Team use (shared projects or folders, members, async review) is a future paid Zoes Cloud feature. v1 stores globally unique IDs and an append-only, attributed revision history so that path needs no rewrite. No cloud code, sync or entitlement in v1. |

**Simplest viable architecture.** Save one bounded, self-contained HTML document per design in pocketd's existing SQLite database, with separately queried metadata. Treat HTML as a file at the import/export boundary. This avoids matching a database transaction to a permanent file rename. Keep thumbnails disposable. Revisit an asset directory only when real designs exceed the agreed single-file budget. No new daemon, database engine, file watcher, sync queue or event-sourcing framework.

**Default scope where the prototype is silent**

- Start with the local owner's desktop and local registry projects. Keep host identity in routes and cache keys. A shared Git remote does not grant access to another machine's library. Do not silently aggregate or copy across daemons. Hide unavailable actions for unsupported hosts and older daemons.
- A folder is a flat organization unit for designs. The sidebar's **Group** contains projects and remains unchanged. No nesting, shared membership ACL, project reassignment, design deletion, team workspace or public link in this slice.
- A design can exist without an accessible origin chat. A project is required at creation. If the project is later removed from the registry, preserve its designs for recovery as described in §5. This is a proposed non-destructive policy.
- Real code must support the active theme and existing platform conventions. The approved dark Mac view is the primary visual baseline. On unsupported renderers retain library, source and export access.

## 3. Walk the approved reference before building

Use the reference selectors as behavioral landmarks. They are not runtime identifiers.

| Try this | Expected result |
| --- | --- |
| Open the HTML | Global library, folder row, compact previews. At 872 CSS px the gallery has four columns. At desktop widths the native left navigation remains visible. |
| Inspect `#folders` | Editorial has Kyoto from zoes and Stillwater from home. Launch assets has Form from research and Wave from home. Product UI has Orbit. Color studies is Unfiled. |
| Click Editorial, then Filter → zoes | Only Kyoto remains. Add home and both designs appear. Remove a chip to remove that project from the filter. Click the active folder again or All designs to leave the folder. |
| Search with `/`, then change sort | Search matches design title, project name or folder name. Order by Recent activity, Name or Project. Keep active project and folder filters while typing. |
| New folder → Summer, then Select | Select Kyoto and Wave, choose Move to… → Summer. The folder now spans two projects. Open both and inspect the project in the composer. |
| Drag Orbit into Summer | The source folder count decreases and Summer increases. Reopening Orbit still uses its original project. |
| Edit Summer from its ellipsis | Rename it, cancel deletion once, then confirm deletion. The three designs are in Unfiled with their content and project links intact. |
| Open a preview | Chat and Design share the workspace. Close Design to reveal normal chat. The chat card reopens the same artifact. Focus Design, restore, resize the divider and return to the library. |
| Select Kyoto's headline | Selection appears in the real composer. Change the text, undo, redo, switch device sizes, preview links, inspect source, export and return. The thumbnail and source reflect the committed edit. |

Use the six records above in isolated fixtures only. Reference code landmarks include `#library`, `#folders`, `#cards`, `#bulk`, `#folderDialog`, `renderGallery`, `renderFolders`, `bindCard`, `manage`, `#chatPane`, `#designPane`, `layout`, `mark` and `choose`. Ignore prototype persistence, hand-written session rows, fake usage, diff counts and timestamps. Production chat always comes from Zoes.

## 4. Map of the existing system

Paths below are relative to the listed roots. Read the indicated behavior before changing it.

### Go · `packages/pocketd`

| Existing source | Reuse or extend |
| --- | --- |
| `cmd/pocketd/serve.go` | Follow the startup path that calls `board.Open(db, reg.Load)`. Construct one design store from the open DB and inject it into the services that need it. |
| `internal/statedb/statedb.go`, `internal/statedb/migrations/001_init.sql` | Existing home-relative DB, embedded migrations, foreign keys, WAL and single connection. Append the next migration. The last file at baseline was `048_bot_memory_project.sql`. Check again before numbering. |
| `internal/registry/registry.go`, `internal/proto/registry.go` | Project identity, upsert, delete, tracked worktrees and Registry v2. Resolve a worktree through the actual registry ownership logic. |
| `internal/board/store.go`, `internal/wsserver/board.go`, `internal/wsserver/groups.go` | Store errors, post-commit notifications, capability gating, owner feed, correlated replies and cancellation. Keep design folders separate from bot groups and Board tickets. |
| `internal/proto/messages.go`, `internal/proto/version.go`, `internal/proto/ticket.go` | ClientMessage, DecodeClient, capabilities, validation and wire types. |
| `internal/peer/check.go`, `internal/peer/scope.go`, `internal/wsserver/wsserver.go` | Register scope for every verb, check negotiated support, dispatch and respect transport limits. MCP delegation and websocket ownership have different scopes. |
| `internal/mcp/page.go`, `internal/mcp/tools_c.go`, `internal/mcp/toolkit.go` | Existing html_render path, bounded inline page and caller identity. Preserve its existing callers. |
| `internal/timeline/timeline.go`, `internal/wsserver/fs.go` | `RenderedPage` checks successful tool output. A path appearing in chat text does not establish provenance. Check actual read permissions again on import. |
| `internal/browser/browser.go`, `internal/wsserver/browser.go`, `internal/mcp/browser.go` | Request-to-owning-desktop routing, deadlines, disconnection and cancellation patterns for live review. |

### Rust · `packages/desktop/crates`

| Existing source | Reuse or extend |
| --- | --- |
| `agents/src/{caps,agents,event,outbox,registry,tickets,golden}.rs` | Capabilities, event decoding, typed model, request correlation, registry projection and golden tests. Use a plain design model for pure logic. |
| `pocket/src/desktop/{chrome,pages}.rs`, `pocket/src/sidebar/{rail,header,sections,aside}.rs` | Screen registration, command palette, Escape routing, rail toggle, project rows and grouping. |
| `pocket/src/board/{top_bar,filter_bar,selection,bulk_bar,page}.rs` | Native search, filter popover, selection anchor, pruning hidden selections, floating bulk action bar and empty states. Reuse shared controls. Keep ticket business rules out of Design. |
| `workspace/src/{workspace,panel,workspaces,tree}.rs`, `pocket/src/panels/{head,strip,tab_face,panel_tabs,divider,expand}.rs` | Existing pane tree, tab identity, placement, drag, resize and restore. |
| `chat/src/{chat,timeline,preview}.rs`, `pocket/src/chat/{tool_row,pages,composer}.rs`, `pocket/src/page_preview.rs` | Successful page tools produce a preview. Inline browser rows are disabled by `INLINE = false` at baseline. Keep cards lightweight. |
| `web/src/{web,page,pick}.rs`, `web/src/pick.js`, `web/src/page/{pointer,glow}.js` | Platform capabilities, element picker, pointer and existing reduced motion handling. |
| `pocket/src/browser/{pick,view,surface,control}.rs`, `pocket/src/composer/{element_card,elements,well}.rs` | Browser placement, existing chat draft attachment and targeting. Preserve permission and observe-only behavior. |
| `conventions/src/conventions.rs`, `pocket/src/desktop.rs` | The Desktop field ceiling is 69 at baseline. Do not increase it. Keep model crates free of drawing dependencies. |

**Other contracts.** Check `packages/protocol/src/{messages,board,index,constants}.ts`, `packages/protocol/test/golden.test.mjs` and `packages/pocketd/internal/proto/testdata/golden/{client,server}`. An additive capability must work through all participating codecs. Existing clients without it must never receive new mandatory events.

### Ownership and composition

```text
Zoes desktop
  rail / project row / chat card
          ↓
  native library and Design pane → isolated web surface
          ↓                         ↑ bounded target / geometry / review
  agents model + typed outbox       │
          ↓                         │
  owner websocket → pocketd design store ← authorized MCP call
                            ↓
                    state/pocketd.db
                            ↓
             explicit export of one revision
                            ├─ local HTML file now
                            └─ paid team sync later (§10)
```

- Suggested new Go files live in `internal/design`, with wire types in `internal/proto/design.go` and dispatch in `internal/wsserver/design.go`. Keep store operations independent of websockets, GPUI and providers. Avoid import cycles between proto, registry and design.
- Suggested Rust modules are `agents/src/design.rs` for typed records and reducers, and `pocket/src/design.rs` plus `pocket/src/design/` for GPUI components. Split files by actual responsibility. No `mod.rs` or new crate for one page.
- Give Design its own entity and subscriptions. Compose it through a feature container. One viable approach is replacing a related top-level field such as the existing browser holder with a composed web-surfaces holder containing Browsers and Design, keeping both independently testable. Prefer a smaller existing composition seam if available. Avoid a sweeping rename, global singleton or storing folder state on Desktop. Verify the conventions tests before building out views.
- Authoritative metadata and content live in pocketd. Desktop owns visible filter chips, selection, scroll, open tabs, cursor and view-local caches. Only local view preferences belong in `desktop.json`. The prototype's localStorage keys are disposable demo data. Do not read another host's files or edit the daemon DB from desktop.

## 5. Persistence and consistency

### Proposed logical schema

Use the project's migration conventions and time units. New IDs for designs, folders and revisions are opaque, stable, independent of names and paths, and **globally unique** (UUIDv7 or an existing project equivalent), so records from several machines can later merge into one team library without renumbering. Model `Unfiled` as a null folder, never as a magic database row.

| Table | Required data and invariants |
| --- | --- |
| `design_folders` | `id` primary key, trimmed `name`, unique comparison key, creation order and timestamps. Unique per daemon. Use the same case-fold function for validation and lookup. |
| `designs` | `id` primary key, `project_id` referencing `projects.id` with ON DELETE SET NULL, optional `folder_id` referencing `design_folders.id` with ON DELETE SET NULL, `origin_host_id` (the daemon that created it), title, `content_rev`, created and content-updated times. Creation requires a live project. |
| `design_revisions` | Append-only. `id` primary key, `design_id` referencing designs, `rev` (the design's `content_rev` it produced, unique per design), `parent_rev` (null for the first), author kind (`user` or `agent`), author ref (local device ID, or agent session ID), `host_id`, created time, canonical UTF-8 HTML. A save inserts one row and advances `designs.content_rev` in one transaction. Never update or reorder a revision. The current document is the row whose `rev` equals `content_rev`. Never select bodies in list queries. |
| `design_origins` | Optional link keyed by a stable local chat/tool-call identity to a design ID and originating revision. Use actual persistent IDs from the timeline. Do not require the chat row to survive. Multiple origins may point at the same design. |
| Existing `meta` | One monotonic `design.catalogVersion` per library for ordered snapshots, invalidation and structural compare-and-set. No wall-clock ordering for correctness. |

Index design lookups by project, folder and content recency with stable ID tie-breaks. Keep the project display name resolved via registry. A rename changes the label everywhere. Do not duplicate an authoritative project list.

### Rules to implement at the store boundary

- Validate nonblank names after trimming. Proposed folder limit is 60 Unicode characters, matching the fixture field's intent. Reserve Unfiled case-insensitively. Reject duplicates, including on rename. Keep the display spelling. The ID remains stable after rename. A folder name is always text, never a path.
- A design has one current document and a history of revisions. Keep every revision's metadata. To bound disk use, a proposed default keeps bodies of the latest 50 revisions per design plus any revision an origin points at; a pruned body leaves its metadata row. Undo and redo write new revisions, they never delete one. v1 shows no history UI.
- Linking the same successful tool call twice must resolve to the same design. Two different calls with identical bytes may be distinct designs. Never deduplicate by title, path or content alone.
- Moving or deleting folders changes neither ownership nor HTML, chat links, content revision, content activity date, thumbnail identity or undo history. Creating and moving into a new folder is one transaction. All items move or none do. Choosing the current destination for every item is a no-op.
- Deleting a folder clears **all** its memberships, including those hidden by filters. Show the unfiltered count in the confirmation. Keep all designs. Only the folder disappears.
- A closed chat, expired timeline, removed worktree, renamed branch, deleted original HTML file or daemon restart cannot remove a design. Worktree paths are context only. Never place canonical content under a checkout.
- On project removal, proposed behavior is to preserve content and folder membership, show “Project unavailable” in the global library, allow owner read/export and disable agent writes. Never attach silently to a later project at the same path. Reuse the registry change notification so a direct registry delete also refreshes open views. Cover the real project removal transaction in an integration test.
- If a thumbnail exists, key it by host, design ID, content revision and viewport profile. It is a cache. Corruption is recoverable. A cache miss must not mark content unsaved.

### Transaction recipe

1. Check the caller and bounded request. Resolve any registry or chat provenance that requires a second store **before** opening the transaction. Do expensive HTML work off the writer.
2. Begin a short transaction. Check the expected catalog version for structural writes, or the exact design ID and expected content revision for content writes (the new revision's `parent_rev`). Recheck live project, target folder and complete input ID set with the transaction itself.
3. Update rows, links and version in that transaction. For bulk moves, deduplicate keys and validate the entire set before applying. Keep the IDs server-bound, use bound SQL parameters. Roll back on any failure.
4. Close rows before further work. `statedb.Open` sets `SetMaxOpenConns(1)`. Calling `db`, another store or a registry callback while holding a transaction or live result set can deadlock. Use only the transaction until commit.
5. After commit, return persisted IDs and versions, then publish a compact change notification. No failed write emits success or invalidation. Keep the originating connection's acknowledgement ahead of its own refresh, as Board does.
6. On a lost reply, reconcile by rereading the catalog or document. Never blindly replay a creation or overwrite. Use a stable create ID or unique origin key for retryable creates. The wire request ID alone is correlation, not persistent deduplication.

**Concurrency example.** Window A edits HTML at revision 7. Window B moves it to Editorial. A saves against revision 7 and advances to 8 without writing any folder field. A second editor still at 7 gets a conflict and retains its draft. A pending folder deletion built from an older catalog must refresh and reconfirm if membership changed. Prefer this conservative behavior before optimizing unrelated refreshes.

## 6. Wire contract and desktop data flow

### Capability and scope

Propose one additive `design.v1` capability for the initial local owner feature. Advertise it only when the store is available. Offer Design only when the selected connection has the capability and the correct principal. Register every owner verb in `peer.Needs`, validate the negotiated cap in dispatch and enforce the owning local host boundary in the handler. Do not trust a client-supplied host, path, title or project name as authorization. Keep independent MCP checks in §9.

Use existing protocol envelopes, error vocabulary, IDs and timestamps. These names describe new messages, not existing endpoints. Keep them consistent across Go, Rust, TypeScript and goldens.

| Proposed request | Payload beyond request ID | Reply or effect |
| --- | --- | --- |
| `design.list` | Optional opaque cursor. First request starts a catalog read. | `design.list` result with catalogVersion, bounded folder and summary records, next cursor if any. Include empty folders. |
| `design.get` | designId | Detail and current document with contentRev. Check access even on cache hits. |
| `design.import` | Origin agent ID and stable tool call identity, or an explicitly chosen local document plus projectId and title | Acknowledge designId, revision and catalogVersion. Repeating the same origin returns the same resource. Reject ambiguous input modes. |
| `design.save` | designId, expectedContentRev, document bytes | Atomically append one revision (parent = expectedContentRev, author from the authenticated caller) and advance the current revision. Reply with the new versions. |
| `design.folder.create` | Stable create ID, name, expectedCatalogVersion, optional designIds | Create one folder and optionally move designs into it in the same transaction. |
| `design.folder.rename` | folderId, name, expectedCatalogVersion | Rename, preserving identity and all memberships. |
| `design.folder.delete` | folderId, expectedCatalogVersion | Move every member to Unfiled and delete only the folder. |
| `design.move` | Nonempty designIds, explicit folderId or explicit null, expectedCatalogVersion | Atomic assignment. Reject missing destination. Null means Unfiled. |
| `design.changed` | Server to subscribed owner, catalogVersion, optional affected design ID and content revision | Invalidate metadata. Refresh the open document only when its content changed. Never include HTML in this event. |

A read-only owner export can use `design.get` and the desktop's user-selected save path. There is no need for a new arbitrary filesystem write verb. A stale viewer requesting export should identify the revision being exported. Never export a different revision silently.

Example wire shape for one operation, shown without host routing metadata.

```json
{
  "type": "design.move",
  "id": "req-37",
  "designIds": ["d-kyoto", "d-wave"],
  "folderId": "f-summer",
  "expectedCatalogVersion": 21
}
```

```json
{
  "type": "ack",
  "id": "req-37",
  "catalogVersion": 22
}
```

Example summary, with project labels joined on desktop from Registry v2.

```json
{
  "designId": "d-kyoto",
  "projectId": "p-zoes",
  "folderId": "f-summer",
  "title": "Kyoto travel guide",
  "contentRev": 8,
  "updatedAt": 1797651000000
}
```

### Delivery and bounds

- In `proto.DecodeClient`, distinguish a missing field from explicit JSON null. Validate IDs, duplicate entries, rune lengths, UTF-8 and payload size before opening a transaction. Limit request arrays and page size explicitly. Proposed starting points are 100 metadata records per page and 500 IDs per move. Bound encoded bytes too. Reject an oversize batch before writing any subset.
- Proposed v1 document budget is 512 KiB **decoded**, consistent with inline `html_render`. Have one definition in Go with boundary fixtures for other clients. Current path-based `html_render` can point at a larger file. Refuse oversize Design import with a useful message while leaving the original preview available.
- Baseline `authedReadLimit` is 1 MiB. The Board comment exception is unrelated. A 512 KiB HTML string can exceed 1 MiB when JSON-escaped. A bounded base64 document field on the detail/write path keeps the encoded size predictable. Check both sizes, test the largest real frame, and keep HTML out of generic logs, activity payloads and reconnect queues. Do not change global read limits.
- Subscribe before taking the first snapshot. Reuse the lifetime of the negotiated owner connection with one lightweight change signal per connection. No implicit bulk push on hello. Fetch the catalog on demand for library, project counts and resolution of chat cards. Coalesce invalidations. Cancel on disconnect. A snapshot cursor binds to a version and stable order. If the version changes mid-read, restart rather than combining pages from different versions.
- Keep a complete lightweight metadata projection on desktop for the local library. Swap it atomically after the last page. Keep the last good view while refreshing. Never select HTML, assets or thumbnails for each entry to compute counts. Compute counts once per projection or filter change, outside render. If scale later requires server filtering, preserve the exact predicates in §7.
- Tag responses with connection generation and request ID. Detail responses also match designId and requested revision. Discard replies from a previous connection, host, tab binding or superseded load. Resolve changes committed during disconnect by authoritative reread on reconnect.
- On a structural conflict, refresh, preserve still-valid selection and explain what changed. Require a fresh destructive action on changed membership. On a content conflict, keep the draft separately and offer reload or export draft. Never report “Saved” until acknowledged. A request timeout means outcome unknown until reconciled.
- Model loading, empty, filtered-empty, offline/stale, error with retry and ready separately. Never show an empty database during a failed refresh. For a new desktop talking to an older daemon, ordinary HTML preview must keep working.

## 7. Library and folder UX specification

### Shell and layout

Register Design alongside the existing pages through the page list, `Screen`, offered check, switch, render, keyboard and Escape paths. Reuse the existing rail, palette and current project context. Add the Design glyph in the same visual slot as the reference. Resolve it against theme assets. If the exact pen glyph is missing, use the project's icon import and attribution conventions.

| Area | Approved behavior and visual targets |
| --- | --- |
| Native window | Existing rail 48 px, sidebar header 42 px, main inset 8 px and radius 12 px at 100%. Keep the user's actual sidebar width, collapse state, groups, machine and theme. Avoid an extra title bar. |
| Project entry | Under an expanded project, one Designs row with a count for that project across all folders. Reuse the sidebar's row height, indent, text truncation, focus and menu behavior. Never add one row per worktree. |
| Library toolbar | Compact Back, Designs, search, Filter, New folder. Prototype 48 px high. Follow Board's 32 px search, 16 px radius, 300 px maximum width and slash key hint. On narrow panes retain icons, tooltips and accessible names. |
| Filters | Anchored project picker about 240 px wide, multi-check rows, Clear and removable chips. Show selected projects in a second row only while active. Use the existing filter and menu primitives. |
| Folders | Collapsible Folders row, save/status feedback right aligned. One compact tile per folder with tinted folder glyph, single-line name, design and distinct-project counts, and ellipsis. Unfiled comes last, has no management actions and accepts drops. |
| Designs | All designs, optional folder breadcrumb, visible result count, sort menu and Select. Preview, title, project · folder, relative time and move affordance. Keep metadata readable and truncate with full tooltip. |
| Bulk actions | Follow Board's floating selection bar, approximately 38 px high, bottom inset 16 px. Selected count, clear and Move to…. Reserve scroll space below the final row. |
| Theme | Use the existing Geist typography, theme tokens, icon sizes and button variants. Reference sizes are 13 px titles, 11–12 px metadata, 9–10 px card radii and 7–8 px small controls. Preserve legibility in both themes. |

**Density is a requirement.** Compute from available library width after sidebar, not total screen width. At desktop use 20 px horizontal inset, 14 px column gap, 18 px design row gap, 10 px folder row gap and approximately 60 px folder tiles. Match the reference's auto-fill grid. Never stretch one or two results to full width.

```text
inner = libraryWidth - 2 * inset
columns = max(1, floor((inner + gap) / (minimum + gap)))
cell = (inner - (columns - 1) * gap) / columns
previewHeight = cell * 860 / 1280
```

Use minimum 180 px on desktop. At library width ≤650 px use 12 px inset, 10 px gap and 152 px minimum. At ≤480 px aim for two compact columns, falling to one only if controls become unusable. For example, an 854 px library at a window width of 872 px with the sidebar collapsed gives four cells of 193 px. At 1320 px with a 288 px sidebar and 18 px frame allowance, the 1014 px library fits five cards. Use the GPUI layout system's pixel rounding. Let the existing shell decide sidebar collapse. The prototype's 1059 px overlay and 779 px single-pane thresholds are visual checkpoints, not new global settings.

### Navigation and filters

- Rail → all designs. Clicking the active unfiltered rail destination returns to the previous session. A project row opens the same library, scoped to that project. A chat card resolves its design directly. The editor's library button returns to the prior folder, filters, sort and scroll where still valid. The project breadcrumb scopes to the source project.
- Use a set of project IDs. Within it combine projects by OR. Combine project, folder and query by AND. Empty project selection means all projects. Distinguish all folders from Unfiled in the view model.
- Compute folder counts after project filtering and before applying the active folder or text query. Count distinct projects by ID. Keep empty folders visible as drop targets. A count filtered to zero never implies a folder is globally empty. Sidebar project counts ignore library filters.
- Search case-insensitively over title, display project name and folder name. Reuse the existing local matching style. Recent activity uses content time descending, Name uses display title, Project sorts by project then title. Break ties deterministically by design ID. Preserve content chronology across folder-only moves.
- Clicking the active tile again or All designs clears only the folder constraint. Empty search → Clear search. No matches for a project → Clear project filter. Empty folder → Show all designs. The true empty library should point the user to saving a page from chat. Do not invent a New design wizard.
- Slash focuses search outside text fields. Escape unwinds the topmost modal/menu, selection, query, folder and finally the page. Keep native input and IME behavior. A second press closes an open popover. An outside click closes it and can activate another trigger immediately. The project checkbox menu stays open for multiple selections. Apply `ui::nested_scroll` to nested lists.
- Virtualize by visible rows. Reflow after width changes without losing the selected design or the first visible item. Keep a bounded thumbnail cache and avoid one live webview per card, including visible cards. Use a neutral fixed-size placeholder for cold or failed previews. Failures never block opening source.

### Folder actions and edge cases

| Interaction | Required result |
| --- | --- |
| New folder | Autofocus name, trim, validate, create once. Expand folded folders. Empty folders survive reload. Reject duplicate or reserved names inline. |
| Ellipsis on folder | Existing native dialog style for rename and Delete. Preserve ID, placement and selection on rename. Autofocus current name. |
| Delete | Explicit second step names the folder and explains that contents move to Unfiled. Cancel changes nothing. Confirm updates counts and clears a deleted active filter. |
| Single move | Card ellipsis → Move to… → destination or new folder. Exclude the current destination when it would do nothing. Offer Unfiled when applicable. |
| Select | Select toggles selection mode. Normal click opens when outside selection mode. Cmd/Ctrl toggles an individual design. Shift selects a contiguous range in the current visible order. Use IDs rather than grid offsets. |
| Bulk move | Show the exact count. Choosing a new folder plus Move is one command. Keep already-correct members in place. Clear selection on success. Retain valid selections on error. |
| Drag | Dragging a picked design moves the picked set. Dragging an unpicked design moves just that one. Highlight the current valid target. Clear highlight on leave, cancellation or failure. The menu path must also work with keyboard only. |
| Changed view | Prune hidden IDs and invalid range anchors on filter, membership or feed changes. Hidden items can never move through a stale bulk bar. Preserve selections across a mere sort. |

## 8. Design document and editor

### Import and origin

1. Preserve ordinary `html_render` behavior. It currently returns a path and title, and its path mode can refer to a worktree. Do not turn every report, chart, diff, edited HTML file or HTML chat preview into a permanent design.
2. Add **Save to Designs** to eligible successful page cards as the first real ingest route. A later explicit Design agent call can create directly. When saving from chat the user should not have to retype the project or title.
3. Resolve the origin on the daemon from the authenticated agent, successful call result and registered project. Validate the actual file with existing filesystem and session policy. Resolve symlinks and the opened file safely. Bound reads and reject non-regular, missing, unsupported or oversized sources. Reuse the authorized page path, not an arbitrary path supplied by the webview. If the page has changed since it was shown, explicitly identify the version being imported.
4. Snapshot the bytes once. Self-contained UTF-8 HTML with embedded CSS, scripts and data assets is the v1 interchange format. An external runtime dependency cannot silently vanish on worktree deletion. If input depends on local siblings or remote resources that cannot be safely bundled, explain how to provide a self-contained page and keep the original preview usable.
5. Save the origin mapping in the same transaction. On success, the card offers Open in Design. Resolve a card by stable IDs, not title or filesystem path. If the original chat was removed, open the design alone and offer existing project chat choices. Never silently attach it to the last unrelated session.

### Pane and controls

- Open next to the originating chat using the real workspace split APIs. Prefer reactivating an existing tab for the same host and design. A proposed typed tab identity is `Tab::Design { host_id, design_id }`. Check all persisted tab readers and exhaustive matches before adopting it. Avoid using temporary file paths as tab IDs or changing the order of the existing eight panel shortcuts.
- Preserve the user's current pane sizes, focus and other tabs. The prototype suggests about 36% chat and 64% canvas on a fresh wide split, with roughly 344 px and 410 px minimums. Use native focus/expand/restore. On narrow windows switch between chat and design. Closing a tab never removes content.
- Header controls in order are the design title/back to library, close tab, save state where space allows, undo, redo, source, export, focus and chat. Use the real composer with current project, worktree, model and permissions. Avoid duplicating transcript metadata.
- Use a quiet dotted stage, white or document-colored frame, project and file label, device and dimensions, compact bottom toolbar and status strip. Select and Preview are exclusive. Desktop is 1280 × 860, tablet 768 × 1024, phone 390 × 844. Change the actual CSS viewport before scaling the frame. Fit on open/device change. Support ±10 percentage points and reset-to-fit. Preserve manual zoom through pane resize. Recompute geometry after scrolling, reflow and display-scale changes.
- Source shows canonical HTML, read-only. A collapsed large data URI must be clearly marked as a display abbreviation. Export writes complete canonical bytes, including embedded assets and the doctype. No editor controls, markers, credentials, screenshots, local paths or runtime bridge code in the output. Preserve the normal save picker and overwrite handling. An explicit worktree export is a copy, with no background synchronization.

### Rendering isolation and thumbnails

- Reuse the existing web abstraction. First prove a separate restricted document surface on the supported platform. It must not share browser account cookies, app credentials, browser-control privileges, privileged scripts, normal navigation history or persistent site storage.
- Keep editor controls in trusted native UI or a trusted isolated wrapper. Render untrusted design markup in a separately constrained context. Do not inherit the prototype's same-origin iframe assumptions. Disable scripts in selection/edit mode. Allow local interactive JS in Preview only after proving isolation, navigation and resource policy. Block network and local file access, top navigation, external app launches, privileged APIs and downloads by default. Keep fragment links working. If isolation is unavailable, fall back to source/export and report the unsupported mode.
- Treat every bridge message and all page text as untrusted. Bind events to a live page instance, host, designId, contentRev and active interaction mode. Validate sizes and coordinates. A page may report a pick. It cannot command file access, send prompts, grant authority, change selection in a different tab or mutate stored HTML.
- Native WKWebView/WebView2 placement differs from app-drawn Chromium. Confirm clipping, hit testing, parking under menus and pointer z-order with each enabled backend. Follow `web::IN_APP` and `web::OFFSCREEN`. Reuse the supported paths. Do not assume that a GPUI overlay will appear above a native webview.
- Generate previews with the same restricted renderer and no pointer or inspector. Prioritize visible cards, bound concurrent work, cancel on navigation and discard late revisions. Generate at save/review where possible. Never decode an entire gallery synchronously on the UI thread.

### Manual editing and undo

- Reuse the existing picker and composer-chip presentation. A design pick includes host, design ID, revision, target identity, short accessible label, selector, bounds and bounded context. Keep action names Text, Larger, Smaller and Color. Preserve the user's preexisting draft and restore it on dismissal. Make the apply action unambiguous. Never send a local text change as an agent prompt.
- In v1 support unambiguous static text and inline style targets. Prefer a unique author-provided ID or stable design marker. Index the original source with a suitable HTML parser that retains spans. A fallback selector must resolve to exactly one source element at the same revision. Avoid regex HTML rewriting, arbitrary script evaluation and serializing a live JS-mutated DOM back to storage.
- For text, patch only the intended text node with escaped text. Retain nested icons, siblings and attributes. For styles, patch just the requested property with validated color or a bounded numeric font size, preserving unrelated declarations. The fixture uses a roughly 12% size step. A mixed-content, dynamic or ambiguous element can still be attached for agent help. Explain why direct editing is disabled.
- An explicit apply produces one revision-checked save. Keep an ordered, bounded undo/redo history per design, never per window globally. Undo and redo are fresh writes against the current revision. Clear redo after a divergent edit. Invalidate incompatible history on external edits. For v1 an in-memory history across tab switches is acceptable. The latest committed HTML must survive restart.
- Keep independent states for saving, saved, conflict, disconnected and failed. Do not overwrite a user's unsaved text on navigation or an inbound update. Offer retry, reload or draft export as appropriate. Preserve a pending draft until the write is acknowledged or explicitly discarded.

## 9. Agent authoring, pointer and review

### Authoring contract

Keep the agent's working language HTML. Use the existing Zoes tool registry, caller grants and timeline. Start with an explicit “Save to Designs” user action. For the agent workflow add only the missing operations. The proposed names below describe intent. Check provider registration, tool discovery, input/output limits and timeline normalization before choosing final names.

| Operation | Required behavior |
| --- | --- |
| Read bound design | Resolve the current design from trusted chat context. Return title, designId, contentRev and editable source or an approved temporary working copy. Bound payload size. Keep thumbnails and embedded asset bytes out of prompts when unnecessary. |
| Save design | Create explicitly from a self-contained page or update a bound design with expectedDesignId and expectedContentRev. Validate the agent's project, origin and authorization again. Return a compact structured receipt with ID, title and resulting revision. |
| Review design | Ask the desktop currently presenting the design to capture the exact revision and viewport. Request measurements for named targets when needed. Return a bounded review artifact and geometry, or a precise unavailable/stale result. |
| Target activity | An operation may name the element it is inspecting or changing. Resolve a validated target and emit transient activity. Avoid a separate high-frequency tool call for every mouse position. |

- Restrict agent access to the active project and explicitly bound design. Membership in a cross-project folder grants **no** additional access. A visible folder name, known ID, pasted path, forged chat text or selector from the page is insufficient. The owner grants a new binding by choosing a design for the chat. Refuse uncertain cross-host or cross-project routing.
- Do not silently reinterpret existing `html_render`, change normal page cards or expose folder management to every agent. Keep the successful tool receipt separate from prompt text. If structured tool output needs a new timeline variant, update both provider normalization paths, stored-history decoding and chat presentation. Older raw calls should remain readable.
- Keep HTML, DOM content, page messages and screenshot text in the untrusted data portion of context. Provide only minimal trusted identifiers. Do not log raw page bodies, copy hidden inputs or pass session credentials into the rendered document.
- Agents may edit an explicit temporary export with their normal coding tools. The daemon imports a bounded snapshot after validation. A temp file, generated thumbnail or branch is never the durable record. A user export is never watched or reclaimed as a temp file.

### Pointer behavior

Use `web/src/page/pointer.js`, the existing picker and browser halo as references. Share geometry and cursor drawing where safe. Browser control has its own commit and click semantics. Design activity is visual feedback only and must never synthesize a click, move the OS pointer or steal focus.

| Event | UI behavior |
| --- | --- |
| No operation | No agent cursor or pulsing outline. |
| Inspect or review begins | Show a named pointer and status for the actual agent. Resolve the target against the expected design and content revision. |
| A new target arrives | Retarget from the current visual position. Briefly outline the measured bounds. If a unique target is unavailable, show status only. |
| Save accepted | Resolve the new revision after layout settles. Indicate the changed target only if it still exists. Ignore geometry from the preceding page instance. |
| User picks an element | User selection wins. Suspend the agent overlay while editing. Never discard the composer draft. |
| Pause / resume | Control the visual follow behavior. The agent keeps running. Resume at the current valid operation. Do not replay a backlog. |
| Finish, cancel, timeout, error, navigation, disconnect | Clear transient geometry and pending callbacks. Restore idle or failure state. Do not leave a phantom agent working. |

Proposed activity payload fields are `hostId`, `designId`, `contentRev`, `agentId`, `operationId`, sequence, phase and optional target. Establish host/agent identity from the authenticated route. Drop mismatched, older and already-completed operations. Keep the live event off durable transcripts and the catalog feed. Publish operation boundaries, animate locally.

- Match the approved violet pointer, agent label and thin target outline. The label must stay inside the viewport, including near right and bottom edges. Mark the overlay inert and excluded from hit tests, accessibility traversal, exports, thumbnails and review screenshots.
- Pick one coordinate space. For viewport-relative `getBoundingClientRect()`, use frame origin plus rect × preview scale. Account for pane scroll once. Apply device-pixel scaling only at the platform boundary. If the overlay is drawn inside the same transformed content, do not scale it a second time. Test 50%, 100%, 150%, phone viewport and 2× display.
- Prototype timing is 300 ms for pointer movement with `cubic-bezier(.77,0,.175,1)` and about 150 ms opacity for the outline. Use existing tokens where available. Interrupt without teleporting. For reduced motion update position immediately and retain the static highlight. No constant synthetic tour or recurring idle timers.
- In GPUI isolate animation in the feature's own entity or `ui::own_view`. Avoid per-frame full-window notifications and backend round trips. Dispose handlers and web surfaces on close.

### Review loop

1. The agent states a short design direction in the user's chat and creates or edits a focused part of the document.
2. Save through the normal version check. Wait for the committed revision, actual viewport layout, fonts and images or a bounded timeout. Render without selection and pointer overlays.
3. Capture the real page and inspect it. Collect clipping, overlap and missing-target evidence. For a responsive change check desktop and phone at minimum. Measurements alone do not constitute a visual review.
4. Report a brief verdict tied to revision and viewport. If an issue is observed, fix it and repeat on the new revision. A later save invalidates the previous verdict for the current design.
5. If no eligible desktop is available, say that visual review is unavailable. Keep the saved work and provide a retry path. Never fabricate a pass, start a second desktop or forward a request to an unrelated active chat.

## 10. Free local, paid team later

**Free means local. Team means paid Zoes Cloud.** v1 ships only the local product: library, folders, editing, preview and export work signed out and without network access, forever, at no cost. A later paid tier lets a team share designs. v1 builds none of it, but must store data so that tier is an additive migration, not a rewrite.

### Target team model (for orientation, not for v1)

- **Async collaboration first.** Members of a team see shared designs, comment, and propose a new revision; the design's owner (or an editor) accepts it. A proposal is a revision whose `parent_rev` is the revision it was made from. Accepting one whose parent is no longer current is a visible conflict, never a silent overwrite.
- **Share unit is a folder or a project**, chosen later. Sharing one design is the degenerate case. Nothing in v1 may assume a single design is the only unit.
- **Authority.** Unshared designs stay authoritative in the owner's pocketd. A shared design's team copy lives in Zoes Cloud; each member's pocketd keeps a local copy and syncs revisions by ID. The revision chain makes divergence detectable.
- **Realtime co-editing** (CRDT, live cursors of other people) is not planned. The model above must not block it, nothing more.

### What v1 must do so that path stays open

| Do in v1 | Why it can't wait |
| --- | --- |
| Globally unique IDs for designs, folders and revisions (§5) | Local integer or per-daemon IDs collide when two members' libraries meet. Renumbering later breaks chat origins, tabs and exports. |
| Append-only `design_revisions` with `parent_rev`, author kind/ref and `host_id` (§5) | History and authorship cannot be backfilled. Without a parent chain, sync can't tell an edit from a conflict. |
| `origin_host_id` on each design | A team library must know which machine a design came from. |
| Undo/redo as new revisions, never deletes | Rewriting history locally would desync a shared copy. |
| Export as a pure function of one or more pinned revisions, with a versioned manifest (format version, design IDs, titles, revisions, entrypoints) | The same bundle later becomes the upload format for a folder or project. |
| Keep content, organization (folders) and transient state (selection, pointer, review) separate | Only content and organization will sync. |

### Deferred to the paid team milestone

- Accounts in teams, members and roles (viewer, commenter, editor), invites, revocation, entitlement checked on the service. The desktop's plan label never authorizes anything.
- A portable project identity across machines (for example a mapping table from local `project_id` to a team project). Add it as a new table; do not overload `projects.id`.
- Comments and their sync, proposal review UI, history UI, notifications.
- Upload, download, sync queue, retry, quota, audit, isolated serving origin for shared HTML.
- Exclude from anything that leaves the machine by default: absolute paths, worktree names, chats, local account data, credentials.

Losing the subscription, revocation or a failed sync must never delete or lock local work: a member keeps their local copies.

Do not create placeholder team, member or billing tables, disabled Share buttons, background jobs or a remote mirror now. Global IDs, the revision chain and the multi-design export are the whole seam.

## 11. Implementation sequence and exit tests

Finish each slice through its public boundary. Keep changes independently reviewable. New module names in this plan are proposals.

### M0 · Establish baselines and integration seams

- [ ] Verify repository revision, scope and prototype fingerprint. Read `CLAUDE.md`, the ADR, interaction rules and the code map in §4.
- [ ] Capture native sidebar, Board filter, ordinary chat with a page card and current browser split. Record theme, viewport, sidebar width and scale.
- [ ] Prove origin → registry project resolution with an ordinary worktree and a Local. Inspect the path, project ID and host ID boundaries. Pick a composition seam that preserves the field ceiling.
- [ ] Run a small platform spike for safe rendering, real selection geometry and capture. Record support by backend. Keep source/export work unblocked if a renderer needs a separate fix.

**Exit:** a verified integration map, known unsupported render paths and an agreed first capture scenario. No unrelated UI change.

### M1 · Durable local store

- [ ] Add the migration, domain operations, transaction tests and startup wiring. Test a fresh database and upgrade from the preceding migration with existing registry, Board and bot records.
- [ ] Implement create/import, ID-based read, document save, summary list, create/rename/delete folder, atomic move and origin deduplication. Make metadata queries independent of document bytes.
- [ ] Test a failed batch, duplicate names, unfiled moves, content conflict, concurrent folder change and project removal. Reopen the database between writes and assertions.
- [ ] Test that every save, undo and redo appends exactly one revision with the right parent, author and host, that body pruning keeps metadata and origin-pinned bodies, and that IDs are globally unique.
- [ ] Verify no writes to the source checkout and no storage in browser state.

**Exit:** two real projects share a persisted folder. Removing a worktree, then deleting the folder, leaves both original documents readable under the correct projects.

### M2 · Protocol and first real artifact

- [ ] Wire scope, capability, message validation, server dispatch, snapshots, acknowledgements and invalidation. Add client/server goldens, Rust decoding and TypeScript schema coverage.
- [ ] Implement the desktop catalog reducer and outbox calls. Handle disconnected, stale and missing-capability cases. Test old client/new daemon and new client/old daemon.
- [ ] Add Save to Designs on an eligible chat page. Use canonical daemon provenance. Provide reopen by ID, safe source view and standalone export. Show a bounded failure when no project or valid source exists.
- [ ] Verify a second connected owner sees committed changes and reconnect catches a missed event. Verify unauthorized principals see no design data.

**Exit:** save a real page from chat, remove the original fixture file, restart the daemon and export bytes equal to the saved revision.

### M3 · Native library and folder management — first user-facing milestone

- [ ] Wire rail, palette, project row, chat card and back navigation. Preserve the existing project sidebar and ordinary session selection.
- [ ] Build the compact virtualized grid and folder strip. Generate real bounded thumbnails using the restricted renderer confirmed in M0. Use fixed-size placeholders when unavailable.
- [ ] Implement project chips, search, sorting, folder scope, counts, empty states, multi-select, drag/drop, move dialog, rename and safe delete.
- [ ] Add fixture data for the six reference designs in an isolated test home. Include duplicate project display names and one unavailable project in additional test cases.
- [ ] Run the §3 folder walkthrough against the native app. Compare captures. Test deleting a folder while a project filter hides another member.

**Exit:** all folder operations work against pocketd without visiting a worktree or activating an agent. The global page and project rows reconcile to identical IDs. The user can reopen or export every design after a restart.

### M4 · Editor and precise user changes

- [ ] Implement native split, close, focus, restore, narrow layout, supported isolated preview, source, export, device viewport and zoom.
- [ ] Bind element selection to the correct chat draft. Implement safe direct edits, conflict handling, undo/redo and thumbnail invalidation. Keep agent-only fallback for ambiguous edits.
- [ ] Verify that switching projects never leaks pending edits, selected elements, browser state or undo history. Test a removed origin chat.

**Exit:** edit Kyoto, switch to Wave, return, undo, redo, restart and reopen. The chosen project, latest HTML and preview agree. Export contains no editor artifacts.

### M5 · Agent workflow

- [ ] Implement explicit Design operations, scoped project checks, structured receipts, target events and review routing. Verify current provider paths with real calls.
- [ ] Add the live pointer, outline, pause/resume, reduced motion, user takeover and cancellation. Handle invisible, stale and disconnected pages.
- [ ] Complete a screenshot → verdict → revision loop. Keep ordinary browser pointer, HTML previews and unrelated chat workflows intact.

**Exit:** a real agent targets a real element. The pointer remains aligned through zoom and resize, stops on completion and never appears in the exported HTML or thumbnail.

### M6 · Release checks

- [ ] Run the matrix in §12, capture before/after and measure large-library behavior. Remove debug-only instrumentation.
- [ ] Check compiled platform variants affected by the change. Record untested backends and limitations honestly. Verify the complete local flow with the network unavailable.
- [ ] Review the diff against the original scope. Document new stable domain terms and module ownership in the existing repository docs where appropriate.
- [ ] Hand off the result with exact commands, failures, captures and remaining work. Leave team and cloud work for a separately approved milestone.

## 12. Verification

### Behavior matrix

| Area | Test | Pass condition |
| --- | --- | --- |
| Identity | Two projects with the same name, two branches and a renamed project | Filter and origin use IDs. No duplicate or reassigned design. |
| Independence | Delete the originating worktree and close the chat in a temporary test project | Owner can reopen and export. No stale checkout dependency. |
| Removal | Remove and re-add a project at the same path | No automatic reassignment to the new ID. Preserved content remains recoverable. |
| Atomicity | Batch contains one missing ID, stale target or invalid project, then retry against fresh state | No partial moves, orphaned new folder or wrong counts. |
| Names | Empty, whitespace, duplicate case, reserved Unfiled, long Unicode, HTML-like text | Deterministic validation. UI displays text literally. |
| Selection | Pick several across projects, filter one away, then move | Only visible selected items move. Counts update immediately after acknowledgement. |
| Deletion | Filter a folder to one project, delete it with hidden members | Confirmation covers the whole folder. Every design survives. |
| Conflict | Two editors apply changes to the same base revision | First accepted. Second preserves its draft. No silent last-write-wins. |
| History | Save, undo, redo, folder move, restart | Each content change is one new revision chained by `parent_rev` with author and host. Folder moves add none. No revision is rewritten. |
| Transport | Lost ack, duplicate create, reconnect during paging, delayed detail from a different host | Exactly one logical record. No stale preview or selection leak. |
| Access | Observe-only client, unsupported daemon, agent bound to another project, unrelated chat with same filename | No unauthorized read/write or fabricated origin. Ordinary preview still works. |
| Content | External resources, large inline images, malformed HTML, scripts, nested icons, repeated labels | Bounded, isolated behavior. No arbitrary paths. Ambiguous edits never corrupt source. |
| Rendering | 390, 768, 872, 1060, 1320 and 1832 px window widths, light/dark, sidebar on/off | Compact grid, readable controls, no clipping or nested scroll traps. Preserve normal workspace layout. |
| Agent | Pause, user pick, missing target, provider failure, late event, closed pane, reduced motion | Correct target or status-only fallback. No fake review or stuck overlay. |
| Performance | 1,000+ metadata rows and cold cache, rapid filter changes, repeated pane open/close | Visible rows drive render cost. No per-card browser, leaked surfaces, growing subscriptions or idle polling loop. |
| Offline | Signed out, disable network, create folders, move, save and export | Entire local workflow succeeds. No network call. |

### Commands and evidence

Run from the repository root unless a subshell changes directory. Start with formatting, lint and type checks on touched packages, then the smallest relevant tests, then wider suites. Adjust package names to the actual implementation. The proposed `internal/design` package must exist before running its commands.

```sh
git status --short
git diff --check
(cd packages/pocketd && gofmt -l internal/design && go vet ./internal/design)
(cd packages/protocol && pnpm typecheck)
(cd packages/desktop && cargo fmt --all -- --check && cargo check -p agents -p pocket)

(cd packages/pocketd && go test ./internal/design -count=1)
(cd packages/pocketd && go test ./internal/statedb ./internal/registry ./internal/peer ./internal/proto ./internal/wsserver ./internal/mcp ./internal/timeline ./cmd/pocketd)
(cd packages/protocol && pnpm test)
(cd packages/desktop && cargo test -p conventions)
(cd packages/desktop && cargo test -p agents -p workspace -p chat -p web -p pocket design)
```

Check how many tests actually ran. A name filter matching zero is not coverage. Run the affected suites without the filter before sign-off. Include provider, browser bridge, migration and concurrency tests when those paths change. Keep Rust behavior tests beside plain model logic. Use real temporary databases and fixture directories. Never run destructive scenarios against the user's projects.

```sh
(cd packages/pocketd && go vet ./... && go test ./...)
(cd packages/pocketd && go test -race ./internal/design ./internal/wsserver)
(cd packages/desktop && cargo build --workspace)
(cd packages/desktop && cargo clippy --workspace --all-targets -- -D warnings)
(cd packages/desktop && cargo test --workspace)
```

Run repository-required formatting and staticcheck for the touched Go code. Use the project's platform CI for affected conditional builds. Inspect format-only diffs and keep unrelated files unchanged.

**Visual evidence.** Use `.ui-review/fixture/capture.sh`, `.ui-review/fixture/fixture.ts` and `packages/desktop/crates/pocket/src/capture.rs`. Add actual fixture routes before referencing new capture steps. Keep the fixture daemon isolated from the user's home. Capture the global library, two-project filter, empty folder, move dialog, deletion with hidden members, selected cards, normal split, focus mode, mobile viewport and stale-save state. Record a short real interaction for the pointer. Include the initiating event and a final idle frame. If native web surfaces are omitted by a capture backend, inspect the real app as well.

### Handoff checklist

- [ ] State the exact baseline and which milestones are complete.
- [ ] Link captures and note visual differences from the approved reference.
- [ ] Show the same ID through chat, project view, global view, move, rename, restart and export.
- [ ] Show the data that survives a removed worktree, folder and origin chat.
- [ ] List migrations, protocol compatibility, test commands and any unverified platform behavior.
- [ ] Confirm no production dependency on the prototype, browser storage, paid account or network.
- [ ] Show that revisions are append-only with parent, author and host, and that IDs are globally unique. State that team features are deferred.

## 13. Frozen wire contract for M1–M3

This section fixes the names §6 left as proposals, so the daemon and the desktop can be built at the same time. Change it only with both sides.

- Capability `design.v1`, advertised only when the design store is open. Owner websocket scope only. No MCP or phone verbs in M1–M3.
- Wire is camelCase, times in Unix milliseconds, IDs are UUIDv7 strings. `document` is the HTML bytes, base64 in JSON (Go `[]byte`), at most 512 KiB decoded.
- Replies to writes reuse `ack` with new optional fields `designId`, `folderId`, `contentRev`, `catalogVersion`. `catalogVersion` starts at 1 and only grows.
- Refusals reuse `error` with these codes: `design_conflict` (stale `expectedCatalogVersion` or `expectedContentRev`), `design_invalid` (bad name, duplicate or reserved name, bad ID, empty or oversized batch), `design_not_found`, `design_too_large`, `design_no_project` (origin has no live registered project), `design_no_page` (no successful page tool result for that call).
- `design.import` takes only an origin: `agentId` plus `callId` of a successful `html_render` tool call in that agent's timeline. The daemon finds the page through `timeline.RenderedPage`, reads it with the existing fs policy, takes the project from the agent's folder through the registry and the title from the page. The same origin twice returns the same design. Choosing a local file is not in M1–M3.
- `design.list` returns the whole catalog in pages of at most 100 designs; `cursor` is opaque and bound to `catalogVersion`. If the version moved during paging, the daemon answers `design_conflict` and the desktop restarts from the first page.
- Desktop joins `projectId` to Registry v2 for names; a design whose project is gone shows "Project unavailable".

Golden fixtures (both sides test against these exact files under `packages/pocketd/internal/proto/testdata/golden/`):

`client/design_list.json`
```json
{"type":"design.list","id":"d1","cursor":"c2"}
```
`client/design_get.json`
```json
{"type":"design.get","id":"d2","designId":"0194b3a0-0000-7000-8000-000000000001"}
```
`client/design_import.json`
```json
{"type":"design.import","id":"d3","agentId":"a1","callId":"call_7"}
```
`client/design_save.json`
```json
{"type":"design.save","id":"d4","designId":"0194b3a0-0000-7000-8000-000000000001","expectedContentRev":7,"document":"PGgxPkt5b3RvPC9oMT4="}
```
`client/design_folder_create.json`
```json
{"type":"design.folder.create","id":"d5","createId":"0194b3a0-0000-7000-8000-0000000000f1","name":"Summer","expectedCatalogVersion":21,"designIds":["0194b3a0-0000-7000-8000-000000000001"]}
```
`client/design_folder_rename.json`
```json
{"type":"design.folder.rename","id":"d6","folderId":"0194b3a0-0000-7000-8000-0000000000f1","name":"Summer 2027","expectedCatalogVersion":22}
```
`client/design_folder_delete.json`
```json
{"type":"design.folder.delete","id":"d7","folderId":"0194b3a0-0000-7000-8000-0000000000f1","expectedCatalogVersion":23}
```
`client/design_move.json`
```json
{"type":"design.move","id":"d8","designIds":["0194b3a0-0000-7000-8000-000000000001","0194b3a0-0000-7000-8000-000000000002"],"folderId":null,"expectedCatalogVersion":24}
```
`server/design_list.json`
```json
{"type":"design.list","id":"d1","catalogVersion":21,"folders":[{"id":"0194b3a0-0000-7000-8000-0000000000f1","name":"Editorial","createdAt":1797650000000}],"designs":[{"id":"0194b3a0-0000-7000-8000-000000000001","projectId":"p-zoes","folderId":"0194b3a0-0000-7000-8000-0000000000f1","title":"Kyoto travel guide","contentRev":8,"originHostId":"h1","createdAt":1797640000000,"updatedAt":1797651000000},{"id":"0194b3a0-0000-7000-8000-000000000002","projectId":null,"folderId":null,"title":"Orbit","contentRev":1,"originHostId":"h1","createdAt":1797640000000,"updatedAt":1797640000000}],"nextCursor":"c2"}
```
`server/design_get.json`
```json
{"type":"design.get","id":"d2","design":{"id":"0194b3a0-0000-7000-8000-000000000001","projectId":"p-zoes","folderId":null,"title":"Kyoto travel guide","contentRev":8,"originHostId":"h1","createdAt":1797640000000,"updatedAt":1797651000000},"document":"PGgxPkt5b3RvPC9oMT4="}
```
`server/design_ack.json`
```json
{"type":"ack","id":"d5","folderId":"0194b3a0-0000-7000-8000-0000000000f1","catalogVersion":22}
```
`server/design_changed.json`
```json
{"type":"design.changed","catalogVersion":22,"designId":"0194b3a0-0000-7000-8000-000000000001","contentRev":8}
```

### M5 additions · agent authoring, review and target activity

Appended for M5; the M1–M3 rules above still hold. Everything here sits under one more capability, `design-agent.v1`, and is for the owner websocket only.

- Capability `design-agent.v1`. pocketd offers it only to the local owner desktop (the same connection conditions as `browser.v1`: local, owner by PID or by token over a unix socket, client id `desktop`, not a direct link) and only together with `design.v1`; it is stripped whenever either condition fails. A client without it never receives `design.review`, `design.reviewCancel` or `design.activity`, and its `design.bind` and `design.reviewResult` are refused.
- Scope: `design.bind` and `design.reviewResult` are owner verbs (`peer.Needs`). Phones, PTYs and MCP delegates get `scope_denied`.
- **Binding.** `design.bind {id, designId, agentId}` is the owner choosing a design for a chat. pocketd resolves the chat's project from its folder through the registry and refuses (`design_forbidden`) a design in another project, whose project was removed, or created on another host; `design_not_found` for an unknown design; `design_invalid` for a malformed id; `design_no_project` when the chat is in no registered project. It stores one binding per chat: every `design.bind` rewrites it, so a desktop that sends it when a pane opens re-points that chat's agent, and its write access, to the design shown. It answers `ack` with `designId` and `contentRev`, and writes no catalog version and sends no `design.changed`. A chat with no explicit binding is bound to the one design its saved pages (`design.import`) point at; with several, none is bound until the owner picks.
- **Presence.** The connection that sent `design.bind` is where pocketd sends that chat's review requests and activity. The desktop therefore sends `design.bind` when it opens the design for the chat, and again after every reconnect while the pane is open. There is no unbind: presence ends with the connection.
- **Review.** An agent's `design_review` makes pocketd send `design.review` to the presenting desktop only (never to another desktop, never to an unrelated chat). `contentRev` is the revision the agent must be judged against; `viewports` are CSS viewports (the page is laid out at that size before it is captured); `targets` are selectors to measure; `deadline` is Unix milliseconds. The desktop renders without selection or pointer overlays, writes one PNG per viewport on this computer (no image bytes on the socket) and answers `design.reviewResult` with the request's `id`:
  - `ok`: `contentRev` equals the request's, `captures` has one entry per requested viewport, in the order asked and echoing its `name`, `width` and `height` (at most 4), each with an absolute `path` to a PNG regular file, pixel size and, per requested selector, `matches` and, for a unique match, `box` in CSS pixels from the page's top left.
  - `stale`: the desktop shows another revision; `contentRev` is the one it has. No captures.
  - `unavailable`: the desktop can't review now (design not open, pane closed, no supported renderer, invisible page); `reason` is short text. No captures.
  pocketd answers the agent only from a result whose `designId` and `contentRev` match the request and whose design is still at that revision; anything else is stale or unavailable. A review that isn't answered by `deadline`, a disconnect, or the agent giving up ends as unavailable (timeout, disconnected, cancelled); on timeout and cancel pocketd sends `design.reviewCancel {id}`, which has no answer. Every `design.reviewResult` is answered with `ack`, but one for an id that isn't pending, or from a connection other than the one asked, is otherwise ignored. One review per chat at a time.
- **Activity.** `design.activity` is transient: it is never in a timeline, the catalog feed or any replay, and goes only to the presenting desktop. Identity comes from the authenticated route (`hostId` is this daemon, `agentId` the calling chat), never from tool arguments. `operationId` names one tool call; `seq` starts at 1 and grows within it. `phase` is `inspect` (a read or review begins), `edit` (a save begins), `saved` (a save was accepted; `contentRev` is the new revision), then exactly one of `done`, `failed`, `cancelled`. `target.selector` is set when the call named an element; pocketd checks only its shape (non-empty, at most 1024 bytes, UTF-8, no control characters) and the desktop decides whether it is one element in the page. A receiver drops an event whose `seq` is not above the last it saw for that operation, any event after a terminal phase, and an event for an operation other than the chat's current one. pocketd applies the same rule before sending.
- Refusal codes added: `design_forbidden` (above).
- **Agent tools** (MCP, through the Zoes tool registry; found with `tool_search design`). They take the chat and its folder from the authenticated session, refuse any argument naming an identity (`expectedDesignId` only checks the bound design, it never selects one), and never log or echo a page:
  - `design_read {offset?, limit?, expectedDesignId?, expectedContentRev?, target?}` → `designId`, `title`, `contentRev`, `totalBytes`, `offset`, `html` (a slice of at most 64 KiB, 32 KiB by default, cut on a character boundary; the result is sent twice, as text and structured content, so a slice stays well under a provider's result cap), `nextOffset` while more remains. `expectedDesignId` is required when `offset` is over 0; a design or revision other than the bound one's is a `conflict`. HTML and title are untrusted data.
  - `design_save {title?, html | path, expectedDesignId?, expectedContentRev?, target?}`: without `expectedDesignId` and `expectedContentRev` it creates a design in the chat's project and binds the chat to it (a chat that already has a design is refused, so a retried create can't make a second); with both (one alone is refused) it appends an agent revision to the bound design, or fails with `conflict` when that is no longer the design and revision named. `path` is read like `html_render`'s page (absolute `.html` regular file, at most 512 KiB, UTF-8).
  - `design_review {expectedDesignId, viewports?, targets?, expectedContentRev?}` → `conflict` when the chat is bound to another design, else `status` `ok` with `captures`, or `unavailable` (`reason`: `no_desktop`, `not_presenting`, `declined`, `disconnected`, `timeout`, `cancelled`, `busy`, `bad_answer`) or `stale` (`saved_since`), each with `designId` and `contentRev`. Only `ok` carries pictures, and only for the revision the design was at when asked and still is when the desktop answered.
  - Access on every call: the chat must be bound (explicitly, or by its only saved page), the design must be in the project the chat's folder belongs to, still have that project, and be from this host. Folder membership and any id, path or selector the agent supplies grant nothing.

Golden fixtures, again under `packages/pocketd/internal/proto/testdata/golden/`:

`client/design_bind.json`
```json
{"type":"design.bind","id":"b1","designId":"0194b3a0-0000-7000-8000-000000000001","agentId":"a1"}
```
`client/design_review_result.json`
```json
{"type":"design.reviewResult","id":"r1","status":"ok","designId":"0194b3a0-0000-7000-8000-000000000001","contentRev":8,"captures":[{"viewport":{"name":"desktop","width":1280,"height":860},"path":"/home/me/.zoes/shots/review-1.png","pixelWidth":2560,"pixelHeight":1720,"targets":[{"selector":"#hero","matches":1,"box":{"x":0,"y":64,"width":1280,"height":320}},{"selector":".cta","matches":0}]},{"viewport":{"name":"phone","width":390,"height":844},"path":"/home/me/.zoes/shots/review-2.png","pixelWidth":780,"pixelHeight":1688}]}
```
`client/design_review_result_unavailable.json`
```json
{"type":"design.reviewResult","id":"r2","status":"unavailable","designId":"0194b3a0-0000-7000-8000-000000000001","contentRev":8,"reason":"This design isn't open in a Design pane"}
```
`client/design_review_result_stale.json`
```json
{"type":"design.reviewResult","id":"r3","status":"stale","designId":"0194b3a0-0000-7000-8000-000000000001","contentRev":9}
```
`server/design_bind_ack.json`
```json
{"type":"ack","id":"b1","designId":"0194b3a0-0000-7000-8000-000000000001","contentRev":8}
```
`server/design_review.json`
```json
{"type":"design.review","id":"r1","agentId":"a1","designId":"0194b3a0-0000-7000-8000-000000000001","contentRev":8,"viewports":[{"name":"desktop","width":1280,"height":860},{"name":"phone","width":390,"height":844}],"targets":["#hero",".cta"],"deadline":1797651030000}
```
`server/design_review_cancel.json`
```json
{"type":"design.reviewCancel","id":"r1"}
```
`server/design_activity.json`
```json
{"type":"design.activity","hostId":"h1","designId":"0194b3a0-0000-7000-8000-000000000001","contentRev":8,"agentId":"a1","operationId":"op1","seq":2,"phase":"edit","target":{"selector":"#hero h1"}}
```
`server/design_activity_done.json`
```json
{"type":"design.activity","hostId":"h1","designId":"0194b3a0-0000-7000-8000-000000000001","contentRev":9,"agentId":"a1","operationId":"op1","seq":4,"phase":"done"}
```
