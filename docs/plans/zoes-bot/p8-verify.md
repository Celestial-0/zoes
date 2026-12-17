# Phase 8: check against the design

> The [review log](../../../.ui-review/CHANGELOG.md) records the menu fixes and remaining layout differences.

The app must look and behave like `.ui-review/prototypes/zoes-bot/zoes-bot.html`, section by section.

## Tasks

### 8.1 Capture steps for every section
From the repository root, capture the 27 sections in prototype order and the additional states in [zoes-bot.txt](../../../.ui-review/fixture/zoes-bot.txt). Some sections share a window, such as the ask card, waiting tray and Activity panel.

```sh
specs=.ui-review/fixture/zoes-bot.txt
xargs .ui-review/fixture/capture.sh .ui-review/shots/zoes-bot/light < "$specs"
sed 's/$/,dark/' "$specs" | xargs .ui-review/fixture/capture.sh .ui-review/shots/zoes-bot/dark
```

### 8.2 Side by side
- For each section:
  - capture the app with `.ui-review/fixture/capture.sh`;
  - screenshot the matching section of `zoes-bot.html`, dark and light;
  - compare them with `/ui-review`.
- Any difference is a bug in the app, not in the design.

### 8.3 Behaviour
For each section, walk through what its demo does in the prototype:
- the reply line, and the pill's jump that lights the original;
- reacting, then taking it back;
- keys 1–9 on a question;
- Back and Next;
- Allow, Always and Deny;
- Show more;
- Merge with its confirm;
- the new-bot steps;
- the menu on right-click and on ⋯;
- a popover's trigger shuts it on a second press (`docs/DESIGN.md`).

### 8.4 Two devices
Check that a second desktop, connected to the same pocketd, sees each of these:
- reactions;
- pinned messages;
- a pinned bot;
- mark as unread;
- a reply's link;
- an image.

### 8.5 Speed
- Re-run the 1200-item chat baselines and the 66-session bench in CLAUDE.md, in release.
- No regression is allowed.

### 8.6 Before asking for a commit
- From `packages/desktop`, run the checks in CLAUDE.md: fmt, build, clippy `-D warnings`, test.
- For pocketd, run gofmt, `go vet` and staticcheck.
- Run the protocol package's golden tests.
