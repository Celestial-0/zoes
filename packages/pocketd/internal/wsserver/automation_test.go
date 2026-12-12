package wsserver

import (
	"database/sql"
	"fmt"
	"path/filepath"
	"slices"
	"testing"
	"time"

	"pocketd/internal/automation"
	"pocketd/internal/board"
	"pocketd/internal/botstore"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
	"pocketd/internal/registry"
	"pocketd/internal/statedb/dbtest"
)

func TestAStoresRefusalOfAFolderInNoProjectAnswersTheUnknownProjectCode(t *testing.T) {
	for name, e := range map[string]proto.Error{
		"board":       boardError("b", fmt.Errorf("save: %w", registry.ErrUnknownProject)),
		"automations": automationError("a", fmt.Errorf("save: %w", registry.ErrUnknownProject)),
	} {
		if e.Code != proto.CodeUnknownProject {
			t.Errorf("%s answered %q", name, e.Code)
		}
	}
}

const helloWithBoardAndAutomations = `{"type":"hello","id":"h","token":"tok","clientId":"c","protocolVersion":3,"caps":["board.v1","automations.v1"]}`

// answer is the reply to the request id, after whatever else the server sent.
func (p *phone) answer(id string) map[string]any {
	p.t.Helper()
	for {
		if m := p.recv(); m["id"] == id && m["type"] != "hello.ok" {
			return m
		}
	}
}

func TestSavingATicketOrAnAutomationInNoProjectAnswersTheUnknownProjectCodeAndSavesNothing(t *testing.T) {
	var db *sql.DB
	var tickets *board.Store
	var autos *automation.Store
	project := t.TempDir()
	_, _, p := local(t, peer.OwnerOf(1), func(s *Server) {
		db = dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
		reg, err := registry.Open(db)
		if err != nil {
			t.Fatal(err)
		}
		if err := reg.AddProject(project, nil); err != nil {
			t.Fatal(err)
		}
		if tickets, err = board.Open(db, reg.Load); err != nil {
			t.Fatal(err)
		}
		if autos, err = automation.Open(db, reg.Load); err != nil {
			t.Fatal(err)
		}
		s.Board, s.Automations, s.Registry = tickets, autos, reg
		s.Scheduler = &automation.Scheduler{Store: autos, Now: time.Now}
		s.Projects = func() []proto.Project { return []proto.Project{{Path: project}} }
	})
	p.send(helloWithBoardAndAutomations)
	elsewhere := t.TempDir()
	ticket := `"provider":"claude","title":"t","prompt":"p","folder":`
	auto := `"provider":"claude","name":"a","prompt":"p","enabled":true,"schedule":{"kind":"interval","everyMin":60},"folder":`
	for id, raw := range map[string]string{
		"b1": `{"type":"board.save","id":"b1","ticket":{` + ticket + q(elsewhere) + `}}`,
		"a1": `{"type":"automation.save","id":"a1","automation":{` + auto + q(elsewhere) + `}}`,
	} {
		p.send(raw)
		if m := p.answer(id); m["type"] != "error" || m["code"] != "unknown_project" {
			t.Errorf("%s: %v", id, m)
		}
	}
	p.send(`{"type":"board.save","id":"b2","ticket":{` + ticket + q(project) + `}}`)
	p.send(`{"type":"automation.save","id":"a2","automation":{` + auto + q(project) + `}}`)
	for _, id := range []string{"b2", "a2"} {
		if m := p.answer(id); m["type"] != "ack" {
			t.Errorf("%s: %v", id, m)
		}
	}
	ts, _ := tickets.Snapshot()
	as, _ := autos.Snapshot()
	if len(ts) != 1 || len(as) != 1 {
		t.Fatalf("saved %+v %+v", ts, as)
	}
}

// The owner turning an automation on, by enable or by a save, is recorded; a save never drops or retargets its bot.
func TestTheOwnerTurningAnAutomationOnIsRecordedAndASaveKeepsItsBot(t *testing.T) {
	var autos *automation.Store
	var bot proto.Automation
	project := t.TempDir()
	every := proto.Schedule{Kind: "interval", EveryMin: 60}
	_, _, p := local(t, peer.OwnerOf(1), func(s *Server) {
		db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
		reg, err := registry.Open(db)
		if err != nil {
			t.Fatal(err)
		}
		if err := reg.AddProject(project, nil); err != nil {
			t.Fatal(err)
		}
		tickets, err := board.Open(db, reg.Load)
		if err != nil {
			t.Fatal(err)
		}
		if autos, err = automation.Open(db, reg.Load); err != nil {
			t.Fatal(err)
		}
		bot, err = autos.Save(proto.Automation{Name: "Nightly", Prompt: "p", Provider: "claude", Folder: project, Schedule: every,
			BotID: "bot_pm", CreatedByBot: "bot_pm"}, time.Now())
		if err != nil {
			t.Fatal(err)
		}
		s.Board, s.Automations, s.Registry = tickets, autos, reg
		s.Scheduler = &automation.Scheduler{Store: autos, Now: time.Now}
		s.Projects = func() []proto.Project { return []proto.Project{{Path: project}} }
	})
	p.send(helloWithBoardAndAutomations)
	p.send(`{"type":"automation.enable","id":"e1","automationId":` + q(bot.ID) + `,"enabled":true}`)
	if m := p.answer("e1"); m["type"] != "ack" {
		t.Fatalf("enable: %v", m)
	}
	on, _ := autos.Automation(bot.ID)
	if !on.Enabled || on.EnabledBy != botstore.Owner || on.EnabledAt == 0 {
		t.Fatalf("enabled: %+v", on)
	}
	form := `"provider":"claude","name":"Renamed","prompt":"p","enabled":true,"schedule":{"kind":"interval","everyMin":60},"folder":` + q(project)
	p.send(`{"type":"automation.save","id":"s1","automation":{"id":` + q(bot.ID) + `,` + form + `}}`)
	if m := p.answer("s1"); m["type"] != "ack" {
		t.Fatalf("save: %v", m)
	}
	saved, _ := autos.Automation(bot.ID)
	if saved.Name != "Renamed" || saved.BotID != "bot_pm" || saved.CreatedByBot != "bot_pm" || saved.EnabledBy != botstore.Owner || saved.EnabledAt != on.EnabledAt {
		t.Fatalf("saved: %+v", saved)
	}
	p.send(`{"type":"automation.save","id":"s2","automation":{` + form + `}}`)
	if m := p.answer("s2"); m["type"] != "ack" {
		t.Fatalf("new: %v", m)
	}
	all, _ := autos.Snapshot()
	i := slices.IndexFunc(all, func(a proto.Automation) bool { return a.ID != bot.ID })
	if i < 0 || all[i].BotID != "" || all[i].EnabledBy != botstore.Owner || all[i].EnabledAt == 0 {
		t.Fatalf("new: %+v", all)
	}
}

// The owner adds a wake to a bot: a new automation may name the bot it runs as, if that bot is here.
func TestANewAutomationCanBeABotsWakeButNotOneOfABotThatIsGone(t *testing.T) {
	var autos *automation.Store
	var bot botstore.Bot
	project := t.TempDir()
	_, _, p := local(t, peer.OwnerOf(1), func(s *Server) {
		db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
		reg, err := registry.Open(db)
		if err != nil {
			t.Fatal(err)
		}
		if err := reg.AddProject(project, nil); err != nil {
			t.Fatal(err)
		}
		tickets, err := board.Open(db, reg.Load)
		if err != nil {
			t.Fatal(err)
		}
		if autos, err = automation.Open(db, reg.Load); err != nil {
			t.Fatal(err)
		}
		bots := botstore.Open(db, filepath.Join(t.TempDir(), "state"), func(string) error { return nil })
		if bot, err = bots.CreateBot(botstore.Bot{Name: "CI Watch"}, []byte("soul"), nil, 1); err != nil {
			t.Fatal(err)
		}
		s.Board, s.Automations, s.Registry, s.Bots = tickets, autos, reg, bots
		s.Scheduler = &automation.Scheduler{Store: autos, Now: time.Now}
		s.Projects = func() []proto.Project { return []proto.Project{{Path: project}} }
	})
	p.send(helloWithBoardAndAutomations)
	form := `"provider":"claude","name":"Weekdays at 9:00","prompt":"Check CI.","enabled":true,"schedule":{"kind":"interval","everyMin":60},"folder":` + q(project)
	p.send(`{"type":"automation.save","id":"s1","automation":{"botId":` + q(bot.ID) + `,` + form + `}}`)
	if m := p.answer("s1"); m["type"] != "ack" {
		t.Fatalf("save: %v", m)
	}
	p.send(`{"type":"automation.save","id":"s2","automation":{"botId":"bot_gone",` + form + `}}`)
	if m := p.answer("s2"); m["type"] != "error" {
		t.Fatalf("a gone bot's wake: %v", m)
	}
	all, _ := autos.Snapshot()
	if len(all) != 1 || all[0].BotID != bot.ID {
		t.Fatalf("automations = %+v, want one wake of %s", all, bot.ID)
	}
	p.send(`{"type":"automation.save","id":"s3","automation":{"id":` + q(all[0].ID) + `,"botId":"bot_other",` + form + `}}`)
	if m := p.answer("s3"); m["type"] != "ack" {
		t.Fatalf("edit: %v", m)
	}
	if edited, _ := autos.Automation(all[0].ID); edited.BotID != bot.ID {
		t.Fatalf("an edit retargeted the wake to %q", edited.BotID)
	}
	p.send(`{"type":"automation.save","id":"s4","automation":{"id":` + q(all[0].ID) + `,"resultsTo":"home","onlyWhenFound":true,` + form + `}}`)
	if m := p.answer("s4"); m["type"] != "ack" {
		t.Fatalf("results: %v", m)
	}
	if edited, _ := autos.Automation(all[0].ID); edited.ResultsTo != proto.ResultsHome || !edited.OnlyWhenFound {
		t.Fatalf("the wake reports to %q, only when found %v", edited.ResultsTo, edited.OnlyWhenFound)
	}
	p.send(`{"type":"automation.save","id":"s5","automation":{"resultsTo":"home",` + form + `}}`)
	if m := p.answer("s5"); m["type"] != "error" {
		t.Fatalf("a Home chat for an automation of no bot: %v", m)
	}
}

// The owner adds a webhook wake from the desktop: the form can't say it is one, so a new schedule of kind webhook makes it.
func TestANewWebhookWakeGetsItsAddressAndAnEditKeepsIt(t *testing.T) {
	var autos *automation.Store
	var bot botstore.Bot
	project := t.TempDir()
	_, _, p := local(t, peer.OwnerOf(1), func(s *Server) {
		db := dbtest.Open(t, filepath.Join(t.TempDir(), "pocketd.db"))
		reg, err := registry.Open(db)
		if err != nil {
			t.Fatal(err)
		}
		if err := reg.AddProject(project, nil); err != nil {
			t.Fatal(err)
		}
		tickets, err := board.Open(db, reg.Load)
		if err != nil {
			t.Fatal(err)
		}
		if autos, err = automation.Open(db, reg.Load); err != nil {
			t.Fatal(err)
		}
		bots := botstore.Open(db, filepath.Join(t.TempDir(), "state"), func(string) error { return nil })
		if bot, err = bots.CreateBot(botstore.Bot{Name: "CI Watch"}, []byte("soul"), nil, 1); err != nil {
			t.Fatal(err)
		}
		s.Board, s.Automations, s.Registry, s.Bots = tickets, autos, reg, bots
		s.Scheduler = &automation.Scheduler{Store: autos, Now: time.Now}
		s.Projects = func() []proto.Project { return []proto.Project{{Path: project}} }
	})
	p.send(helloWithBoardAndAutomations)
	form := `"provider":"claude","name":"Webhook","prompt":"Check CI.","enabled":true,"schedule":{"kind":"webhook"},"folder":` + q(project)
	p.send(`{"type":"automation.save","id":"w1","automation":{"botId":` + q(bot.ID) + `,"resultsTo":"home","onlyWhenFound":true,` + form + `}}`)
	if m := p.answer("w1"); m["type"] != "ack" {
		t.Fatalf("save: %v", m)
	}
	all, _ := autos.Snapshot()
	if len(all) != 1 || !all[0].Webhook || all[0].WebhookToken == "" || all[0].BotID != bot.ID {
		t.Fatalf("automations = %+v, want one webhook wake of %s with its token", all, bot.ID)
	}
	token := all[0].WebhookToken
	p.send(`{"type":"automation.save","id":"w2","automation":{"id":` + q(all[0].ID) + `,"resultsTo":"new",` + form + `}}`)
	if m := p.answer("w2"); m["type"] != "ack" {
		t.Fatalf("edit: %v", m)
	}
	if edited, _ := autos.Automation(all[0].ID); !edited.Webhook || edited.WebhookToken != token || edited.ResultsTo != proto.ResultsNew {
		t.Fatalf("an edit changed the webhook: %+v", edited)
	}
}
