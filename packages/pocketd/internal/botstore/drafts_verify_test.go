package botstore

// The draft-acceptance verification (.claude/skills/verify-draft-acceptance). It runs the real AcceptDraft,
// DismissDraft and ExpireDrafts against a real pocketd.db and state folder, and checks three promises:
//
//  1. Of any mix of accepts and dismissals of one draft at once, exactly one wins, and one set is made.
//  2. An accept that fails at any of its database writes, or at a bot folder, leaves no row and no folder and the
//     draft open, and a retry then makes the set once.
//  3. An accept makes exactly the body it accepted (the stored one, or the owner's edits); an expired, dismissed or
//     accepted draft makes nothing.
//
// "Makes the set" is judged by picture: the store as the owner sees it, with ids replaced by names, compared with
// the picture of the same accept done alone on a fresh store.

import (
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"math/rand/v2"
	"os"
	"path/filepath"
	"slices"
	"strconv"
	"strings"
	"sync"
	"testing"
)

// acceptCase is one draft the checks accept: how PM proposes it, the owner's edits for it, and the one path a
// failed accept of it is known to leave behind ("" for none, as for every case since F1 was fixed).
type acceptCase struct {
	name     string
	propose  func(s *Store, pm string) (Draft, error)
	edits    json.RawMessage
	leftover string
}

func acceptCases() []acceptCase {
	skill := func(name, body string) func(s *Store, pm string) (Draft, error) {
		return func(s *Store, pm string) (Draft, error) {
			return s.Propose(pm, DraftSkill, mustJSON(SkillDraft{Name: name, Body: body}), "why", 1)
		}
	}
	return []acceptCase{{
		name: "bot draft with two skills",
		propose: func(s *Store, pm string) (Draft, error) {
			return s.ProposeBot(pm, BotDraft{Name: "SEO", Soul: "You audit the site.", Connectors: []string{"Search Console"},
				Skills: []SkillDraft{{Name: "audit-checklist", Body: "# Audit\n"}, {Name: "keywords", Body: "# Keywords\n"}}}, "why", 1)
		},
		edits: mustJSON(map[string]BotDraft{"bot": {Name: "SEO", Soul: "You audit the shop.",
			Skills: []SkillDraft{{Name: "audit-checklist", Body: "# Audit v2\n"}}}}),
	}, {
		name:    "skill draft for a new skill",
		propose: skill("weekly-report", "List the pages that fell."),
		edits:   mustJSON(map[string]SkillDraft{"skill": {Name: "weekly-report", Body: "List the pages that rose."}}),
	}, {
		name:    "skill draft replacing an approved skill",
		propose: skill("triage", "Triage v2."),
		edits:   mustJSON(map[string]SkillDraft{"skill": {Name: "triage", Body: "Triage v3."}}),
	}}
}

// setup is a fresh store holding PM (with the approved skill triage) and c's draft, open, proposed by PM.
func (c acceptCase) setup(t *testing.T) (*fixture, Draft) {
	t.Helper()
	f := newStore(t)
	pm, err := f.s.CreateBot(Bot{Name: "PM"}, []byte("soul of PM"), map[string][]byte{"triage/SKILL.md": []byte("# Triage\n")}, 1)
	if err != nil {
		t.Fatal(err)
	}
	d, err := c.propose(f.s, pm.ID)
	if err != nil {
		t.Fatal(err)
	}
	return f, d
}

// accepted is the picture of c accepted once with edits on a fresh store, nothing else happening.
func (c acceptCase) accepted(t *testing.T, edits json.RawMessage) []string {
	t.Helper()
	f, d := c.setup(t)
	if _, err := f.s.AcceptDraft(d.ID, edits, 2); err != nil {
		t.Fatalf("%s: a lone accept failed: %v", c.name, err)
	}
	return picture(t, f)
}

// picture is every bot, group, member, approved skill and connector row, and every folder and file under state,
// with each bot's and group's id replaced by its name. A folder no row names keeps its id, so an orphan shows.
func picture(t *testing.T, f *fixture) []string {
	t.Helper()
	named := map[string]string{} // bot id, group id and group folder -> "bot:<name>" / "group:<name>"
	var out []string
	each := func(query string, dest []any, fn func()) {
		rows, err := f.db.Query(query)
		if err != nil {
			t.Fatal(err)
		}
		defer rows.Close()
		for rows.Next() {
			if err := rows.Scan(dest...); err != nil {
				t.Fatal(err)
			}
			fn()
		}
		if err := rows.Err(); err != nil {
			t.Fatal(err)
		}
	}
	name := func(id string) string {
		if n, ok := named[id]; ok {
			return n
		}
		return "?" + id
	}
	var a, b, c, d string
	each(`SELECT id, name, first_run, '' FROM bots`, []any{&a, &b, &c, &d}, func() {
		named[a] = "bot:" + b
		out = append(out, "bot "+b+" first_run="+c)
	})
	each(`SELECT id, name, folder, '' FROM bot_groups`, []any{&a, &b, &c, &d}, func() {
		named[a], named[c] = "group:"+b, "group:"+b
		out = append(out, "group "+b)
	})
	each(`SELECT group_id, bot_id, position, '' FROM group_members`, []any{&a, &b, &c, &d}, func() {
		out = append(out, "member "+name(a)+" #"+c+" "+name(b))
	})
	each(`SELECT bot_id, name, sha256, '' FROM bot_skills`, []any{&a, &b, &c, &d}, func() {
		out = append(out, "approved "+name(a)+"/"+b+" "+c[:12])
	})
	each(`SELECT bot_id, name, '', '' FROM bot_connectors`, []any{&a, &b, &c, &d}, func() {
		out = append(out, "connector "+name(a)+"/"+b)
	})
	err := filepath.WalkDir(f.state, func(path string, e fs.DirEntry, err error) error {
		if err != nil || path == f.state {
			return err
		}
		rel, _ := filepath.Rel(f.state, path)
		parts := strings.Split(filepath.ToSlash(rel), "/")
		if len(parts) >= 2 {
			if n, ok := named[parts[0]+"/"+parts[1]]; ok { // a group's folder, groups/<id>
				parts = append([]string{n}, parts[2:]...)
			} else if parts[0] == "bots" {
				parts[1] = name(parts[1])
			}
		}
		rel = strings.Join(parts, "/")
		if e.IsDir() && len(parts) == 1 { // bots/ and groups/ hold every bot and group: a container, not a half-made one
			return nil
		}
		if e.IsDir() {
			out = append(out, "dir "+rel)
			return nil
		}
		body, err := os.ReadFile(path)
		if err != nil {
			return err
		}
		out = append(out, "file "+rel+" "+SkillSHA(body)[:12])
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	slices.Sort(out)
	return out
}

// changed is each line in only one of two pictures, marked - (only in was) or + (only in now), leaving out the
// lines about leftover and what is under it.
func changed(was, now []string, leftover string) []string {
	var out []string
	keep := func(line string) bool {
		_, path, _ := strings.Cut(line, " ")
		path, _, _ = strings.Cut(path, " ")
		return leftover == "" || (path != leftover && !strings.HasPrefix(path, leftover+"/"))
	}
	for _, l := range was {
		if !slices.Contains(now, l) && keep(l) {
			out = append(out, "- "+l)
		}
	}
	for _, l := range now {
		if !slices.Contains(was, l) && keep(l) {
			out = append(out, "+ "+l)
		}
	}
	return out
}

func draftStatus(t *testing.T, f *fixture, id string) string {
	t.Helper()
	var status string
	if err := f.db.QueryRow(`SELECT status FROM bot_drafts WHERE id = ?`, id).Scan(&status); err != nil {
		t.Fatal(err)
	}
	return status
}

// installFaults puts a trigger before every insert, update and delete on every table, which fails the write that
// brings the counter in table fault to 0. armFault sets the counter: k fails the k-th write from now, -1 none.
func installFaults(t *testing.T, f *fixture) {
	t.Helper()
	if _, err := f.db.Exec(`CREATE TABLE fault (n INTEGER NOT NULL); INSERT INTO fault VALUES (-1)`); err != nil {
		t.Fatal(err)
	}
	var tables []string
	rows, err := f.db.Query(`SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND name != 'fault' AND sql NOT LIKE 'CREATE VIRTUAL%'`)
	if err != nil {
		t.Fatal(err)
	}
	for rows.Next() {
		var n string
		if err := rows.Scan(&n); err != nil {
			t.Fatal(err)
		}
		tables = append(tables, n)
	}
	rows.Close()
	for _, table := range tables {
		for _, op := range []string{"INSERT", "UPDATE", "DELETE"} {
			if _, err := f.db.Exec(fmt.Sprintf(`CREATE TRIGGER "fault_%[1]s_%[2]s" BEFORE %[2]s ON "%[1]s" BEGIN
	UPDATE fault SET n = n - 1 WHERE n > 0;
	SELECT RAISE(ABORT, 'injected fault') FROM fault WHERE n = 0;
END`, table, op)); err != nil {
				t.Fatalf("hooking %s %s: %v", op, table, err)
			}
		}
	}
}

func armFault(t *testing.T, f *fixture, k int) {
	t.Helper()
	if _, err := f.db.Exec(`UPDATE fault SET n = ?`, k); err != nil {
		t.Fatal(err)
	}
}

// Promise 2, for every write an accept makes: a fault at its k-th database write (k = 1, 2, … until the accept
// makes fewer writes than k) leaves the picture as it was and the draft open; a retry then makes the same set as a
// lone accept, and a third accept is refused as gone. Done for each case, accepted as stored and with edits.
func TestAnAcceptFailingAtAnyWriteLeavesNothingAndARetryMakesOneSet(t *testing.T) {
	for _, c := range acceptCases() {
		for _, edits := range []json.RawMessage{nil, c.edits} {
			label := fmt.Sprintf("%s, edited %t", c.name, edits != nil)
			want := c.accepted(t, edits)
			for k := 1; ; k++ {
				if k > 64 {
					t.Fatalf("%s: still failing at write %d", label, k)
				}
				f, d := c.setup(t)
				installFaults(t, f)
				before := picture(t, f)
				armFault(t, f, k)
				_, err := f.s.AcceptDraft(d.ID, edits, 2)
				armFault(t, f, -1)
				if err == nil {
					if diff := changed(want, picture(t, f), ""); len(diff) > 0 {
						t.Fatalf("%s: the accept made\n%s", label, strings.Join(diff, "\n"))
					}
					t.Logf("%s: a fault at each of its %d writes left nothing", label, k-1)
					break
				}
				if !strings.Contains(err.Error(), "injected fault") {
					t.Fatalf("%s, fault at write %d: accept = %v, want the injected fault", label, k, err)
				}
				if diff := changed(before, picture(t, f), c.leftover); len(diff) > 0 {
					t.Fatalf("%s, fault at write %d: a failed accept left\n%s", label, k, strings.Join(diff, "\n"))
				}
				if s := draftStatus(t, f, d.ID); s != DraftOpen {
					t.Fatalf("%s, fault at write %d: draft %s after a failed accept, want open", label, k, s)
				}
				if _, err := f.s.AcceptDraft(d.ID, edits, 3); err != nil {
					t.Fatalf("%s, fault at write %d: the retry = %v", label, k, err)
				}
				if diff := changed(want, picture(t, f), ""); len(diff) > 0 {
					t.Fatalf("%s, fault at write %d: the retry made, against a lone accept\n%s", label, k, strings.Join(diff, "\n"))
				}
				if _, err := f.s.AcceptDraft(d.ID, edits, 4); !errors.Is(err, ErrDraftGone) {
					t.Fatalf("%s, fault at write %d: a third accept = %v, want ErrDraftGone", label, k, err)
				}
			}
		}
	}
}

// Promise 2 at a folder: a bot accept whose folder can't be made (state/bots refuses it) leaves no folder, no row,
// and the draft open; once it can, a retry makes one set.
func TestABotAcceptWhoseFolderCantBeMadeLeavesNothing(t *testing.T) {
	c := acceptCases()[0]
	want := c.accepted(t, nil)
	f, d := c.setup(t)
	before := picture(t, f)
	bots := filepath.Join(f.state, "bots")
	if err := os.Chmod(bots, 0o500); err != nil {
		t.Fatal(err)
	}
	_, err := f.s.AcceptDraft(d.ID, nil, 2)
	if err := os.Chmod(bots, 0o700); err != nil {
		t.Fatal(err)
	}
	if !errors.Is(err, fs.ErrPermission) {
		t.Fatalf("accept = %v, want a permission error", err)
	}
	if diff := changed(before, picture(t, f), ""); len(diff) > 0 || draftStatus(t, f, d.ID) != DraftOpen {
		t.Fatalf("a failed accept left draft %s and\n%s", draftStatus(t, f, d.ID), strings.Join(diff, "\n"))
	}
	if _, err := f.s.AcceptDraft(d.ID, nil, 3); err != nil {
		t.Fatal(err)
	}
	if diff := changed(want, picture(t, f), ""); len(diff) > 0 {
		t.Fatalf("the retry made, against a lone accept\n%s", strings.Join(diff, "\n"))
	}
}

// draftOp is one client's call on the draft in a race: accept as stored, accept with the case's edits, dismiss,
// or an expiry sweep, at time now.
type draftOp struct {
	verb string
	now  int64
}

// Promises 1 and 3, over random races: 2 to 24 calls on one draft at once, each an accept as stored, an accept with
// edits, a dismissal or an expiry sweep, a tenth of them after the draft's fourteen days. At most one accept or
// dismissal wins and every other is refused as gone; an accept that won ran before expiry and made exactly the
// lone accept of its own body; a dismissal or no winner made nothing. DRAFT_SEED replays a run; DRAFT_ROUNDS
// sets how many races (default 60).
func TestAcceptsAndDismissesOfOneDraftAtOnceLetExactlyOneWin(t *testing.T) {
	seed, _ := strconv.ParseUint(os.Getenv("DRAFT_SEED"), 10, 64)
	if seed == 0 {
		seed = rand.Uint64()
	}
	rounds, _ := strconv.Atoi(os.Getenv("DRAFT_ROUNDS"))
	if rounds <= 0 {
		rounds = 60
	}
	t.Logf("DRAFT_SEED=%d DRAFT_ROUNDS=%d", seed, rounds)
	r := rand.New(rand.NewPCG(seed, seed))
	cases := acceptCases()
	lone := map[string][]string{}
	for round := range rounds {
		c := cases[r.IntN(len(cases))]
		f, d := c.setup(t)
		before := picture(t, f)
		ops := make([]draftOp, 2+r.IntN(23))
		for i := range ops {
			ops[i] = draftOp{verb: []string{"accept", "accept", "accept edited", "accept edited", "dismiss", "dismiss", "expire"}[r.IntN(7)], now: 2}
			if r.IntN(10) == 0 {
				ops[i].now = d.ExpiresAt + int64(r.IntN(2))
			}
		}
		errs := make([]error, len(ops))
		var start, done sync.WaitGroup
		start.Add(1)
		for i, op := range ops {
			done.Add(1)
			go func() {
				defer done.Done()
				start.Wait()
				switch op.verb {
				case "accept":
					_, errs[i] = f.s.AcceptDraft(d.ID, nil, op.now)
				case "accept edited":
					_, errs[i] = f.s.AcceptDraft(d.ID, c.edits, op.now)
				case "dismiss":
					errs[i] = f.s.DismissDraft(d.ID, op.now)
				case "expire":
					_, errs[i] = f.s.ExpireDrafts(op.now)
				}
			}()
		}
		start.Done()
		done.Wait()

		label := fmt.Sprintf("round %d (DRAFT_SEED=%d), %s, %v", round, seed, c.name, ops)
		won := -1
		for i, op := range ops {
			switch {
			case op.verb == "expire" && errs[i] != nil:
				t.Fatalf("%s: a sweep failed: %v", label, errs[i])
			case op.verb == "expire":
			case errs[i] == nil && won >= 0:
				t.Fatalf("%s: both %s and %s won", label, ops[won].verb, op.verb)
			case errs[i] == nil:
				won = i
			case !errors.Is(errs[i], ErrDraftGone):
				t.Fatalf("%s: a losing %s got %v, want ErrDraftGone", label, op.verb, errs[i])
			}
		}
		status, now := draftStatus(t, f, d.ID), picture(t, f)
		want, wantStatus := before, []string{DraftOpen, DraftExpired}
		if won >= 0 {
			wantStatus = []string{DraftDismissed}
			if ops[won].now >= d.ExpiresAt {
				t.Fatalf("%s: %s won at %d, after the draft expired at %d", label, ops[won].verb, ops[won].now, d.ExpiresAt)
			}
		}
		if won >= 0 && ops[won].verb != "dismiss" {
			var edits json.RawMessage
			if ops[won].verb == "accept edited" {
				edits = c.edits
			}
			key := c.name + ops[won].verb
			if lone[key] == nil {
				lone[key] = c.accepted(t, edits)
			}
			want, wantStatus = lone[key], []string{DraftAccepted}
		}
		if !slices.Contains(wantStatus, status) {
			t.Fatalf("%s: draft %s, want %v", label, status, wantStatus)
		}
		if diff := changed(want, now, ""); len(diff) > 0 {
			t.Fatalf("%s: against what the winner alone makes\n%s", label, strings.Join(diff, "\n"))
		}
	}
}

// Promise 3 when no one races: an expired, dismissed or accepted draft makes nothing, and accepting as stored
// makes exactly the stored body (each case's lone accept differs from its edited one).
func TestADraftThatIsNotOpenMakesNothingAndAcceptAsStoredMakesTheStoredBody(t *testing.T) {
	for _, c := range acceptCases() {
		if diff := changed(c.accepted(t, nil), c.accepted(t, c.edits), ""); len(diff) == 0 {
			t.Fatalf("%s: accepting as stored and with edits made the same", c.name)
		}
		for _, closed := range []string{"expired", "dismissed", "accepted"} {
			f, d := c.setup(t)
			at := int64(2)
			switch closed {
			case "expired":
				at = d.ExpiresAt
			case "dismissed":
				if err := f.s.DismissDraft(d.ID, 2); err != nil {
					t.Fatal(err)
				}
			case "accepted":
				if _, err := f.s.AcceptDraft(d.ID, nil, 2); err != nil {
					t.Fatal(err)
				}
			}
			before := picture(t, f)
			for _, edits := range []json.RawMessage{nil, c.edits} {
				if _, err := f.s.AcceptDraft(d.ID, edits, at); !errors.Is(err, ErrDraftGone) {
					t.Fatalf("%s, %s: accept = %v, want ErrDraftGone", c.name, closed, err)
				}
			}
			if diff := changed(before, picture(t, f), ""); len(diff) > 0 {
				t.Fatalf("%s, %s: an accept of a closed draft made\n%s", c.name, closed, strings.Join(diff, "\n"))
			}
		}
	}
}
