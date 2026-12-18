---
name: ui-review-report
description: Test a UI journey and create or update an interactive, offline HTML report with screenshots, functional evidence, UX findings and optional design comparisons. Use for /ui-review-report, QA handoffs, or requests like "chạy thật rồi cập nhật report" and "báo cáo kiểm thử UI bằng HTML".
---

# UI review report

Deliver a readable verdict, a reproducible evidence trail and a working HTML file. Write for the user in their language. Keep the app unchanged unless the request includes fixes.

## Decide what to prove

- Resolve the feature, changed build, user goal and expected outcome from the request, current diff and existing review artifacts. If the user only wants a report from existing evidence, preserve its dates and identify it as a prior run.
- Map each claim to an action, the visible result and an independent observable when applicable. Start with the main path. Cover relevant empty, pending, error, retry, cancellation, keyboard and narrow-window states. Include transitions that can leave stale UI.
- Prefer the real app and relevant services in a disposable profile with test data. Identify every simulated boundary. A real window with scripted replies proves rendering and input. A real service with a scripted worker still leaves live execution unverified. Report blocked or untested steps explicitly and continue independent checks.
- Use a fresh evidence directory such as `.ui-review/shots/verify/<feature>-<run>/`. Keep raw logs and local identifiers private. Record build, local changes, platform, viewport, theme, timezone, commands and test totals. Separate older suite results from today's checks.

## Exercise the journey

Use actual clicks, keystrokes or accessibility actions. Seed only the starting state. Capture before the decisive action, while pending and after the result. Wait for a specific state with a timeout. Check the outcome before retrying an action that could run twice. Read every image you cite.

Correlate the same item across UI, request, acknowledgement and stored state. Verify persistence by reopening, reconnecting or restarting only the isolated processes as appropriate. Compare counts, order, content and duplicates before and after. A success toast alone cannot establish persistence.

For Zoes desktop, read `.claude/skills/verify-zoes/SKILL.md` and the relevant recipe when present. Its normal driver uses a **fake pocketd**. For live verification use a separate real daemon, local test project, isolated desktop and an authorized worker. Keep the user's running app, daemon and sockets intact. On Linux use a private display and window screenshots if native capture is unavailable. An internal capture step that opens the destination cannot prove navigation.

For example, test Bot Tasks by giving the bot a read-only lookup with an answer hidden from the prompt. Verify the actual delegation and child ID, the Start decision, status counts, a worker result against the source file and owner/bot comments on the same task. Compare Activity with returned events before and after reopening. Distinguish Tasks from Board. Adapt the checks to the feature.

## Judge the UI

Inspect hierarchy, typography, spacing, affordances, clipping, focus, status clarity and stale content. For each issue describe the action, observed vs expected behavior, impact and evidence. Link the relevant steps. Mark a fix verified only after replaying it.

When a design exists, capture the same content, state, theme, viewport and scale on both sides. Use the project's UI review workflow where available. Label fixture comparisons separately. Explain differences such as font rasterization, sidebar width or changing content. Pixel mismatch measures visual difference and does not imply functional failure. Omit comparisons without a trustworthy reference.

## Build the report

Write `review.json` under the evidence root. Use relative image paths inside that root. Include only reviewed, shareable text and screenshots. Redact private content before embedding. The following illustrates the format with fictional data. Replace all values with observed evidence.

```json
{
  "lang": "en",
  "title": "Saved filters",
  "summary": "The filter survives reload. The toolbar count updates only after reopening.",
  "build": "2026-05-14 · Linux · dev build 8ac12d4 · UTC+7",
  "scope": "Desktop and local database live. Sync simulated. Mobile untested.",
  "steps": [
    {"label":"Save filter","time":"10:21:03","image":"save.png","note":"The selected filter appears immediately. The toolbar still shows zero."},
    {"label":"Reopen","time":"10:21:08","image":"reopen.png","note":"The same filter returns and the count becomes one."}
  ],
  "checks": [
    {"label":"Persistence","status":"pass","proof":"One matching row before and after reload."},
    {"label":"Toolbar count","status":"fail","proof":"Zero shown for one active filter until reload."},
    {"label":"Remote sync","status":"skipped","proof":"The remote service was simulated."}
  ],
  "findings": [
    {"title":"Stale toolbar count","detail":"After Save the count stays at zero. Update it alongside the list so users can see that filtering is active.","steps":[1,2]}
  ],
  "pairs": [
    {"label":"Filters · light · wide","design":"design.png","actual":"app.png","note":"Fixture data. The narrower label wraps onto two lines."}
  ]
}
```

Use `vi` or `en` for the controls. Checks use `pass`, `fail`, `blocked` or `skipped`. Times, findings and pairs are optional. Step links are one-based. Use an empty steps array when screenshots are unavailable and explain the gap. The renderer computes the heatmap and mismatch at original resolution for equal-size pairs.

From the repository root, replace the example directory with the run directory.

```sh
run=.ui-review/shots/verify/feature-run
uv run .agents/skills/ui-review-report/scripts/render.py "$run/review.json" "$run/report.html"
```

A Python environment with Pillow can run the same command using `python3` in place of `uv run`. For updates, preserve relevant earlier evidence with its provenance, rebuild and recheck the file.

## Verify and deliver

- Open the HTML offline in a browser. Test each step, issue link, comparison mode, slider, zoom and Escape where present. Check image decoding, layout at desktop and phone widths, console errors and accidental external requests.
- Share the HTML path or attachment. If the user requested a preview, serve just the sanitized HTML in a dedicated directory on the requested network. Verify the actual URL and downloaded file. Keep raw evidence, credentials, repo files and unrelated services outside the web root.
- Stop only temporary processes you started, keeping a requested preview available. Give the report link first, then the outcome, unresolved issues, simulated boundaries, untested scope and preview expiry when applicable.
