package wsserver

import (
	"context"
	"errors"
	"log"
	"slices"

	"pocketd/internal/design"
	"pocketd/internal/fsview"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
	"pocketd/internal/timeline"
	"pocketd/internal/worktree"
)

var errNoPage = errors.New("That page isn't in this chat anymore")

var errNotUTF8 = errors.New("That page isn't UTF-8 text")

// designFeed sends design.changed to an owner that negotiated design.v1, for every change committed from then on.
func (c *conn) designFeed(caps []string) {
	if c.s.Design == nil || !c.who.Has(peer.Own) || !slices.Contains(caps, proto.CapDesign) || c.stopDesign != nil {
		return
	}
	events, cancel := c.s.Design.Subscribe()
	ctx, stop := context.WithCancel(c.ctx)
	c.stopDesign = func() { stop(); cancel() }
	go func() {
		for {
			select {
			case <-ctx.Done():
				return
			case ev := <-events:
				c.sendDesignChanged(ev)
			}
		}
	}()
}

// sendDesignChanged waits for a verb in flight, so its ack comes first.
func (c *conn) sendDesignChanged(ev design.Event) {
	c.designMu.Lock()
	defer c.designMu.Unlock()
	c.send(proto.NewDesignChanged(ev.CatalogVersion, ev.DesignID, ev.ContentRev))
}

func (c *conn) designVerb(m proto.ClientMessage) error {
	if c.s.Design == nil || !c.who.Has(peer.Own) || !slices.Contains(c.caps, proto.CapDesign) {
		return proto.ErrMalformed
	}
	if m.Type == "design.import" {
		// It reads a file, which may be slow; the conn's other messages don't wait.
		go c.designReply(m)
		return nil
	}
	c.designReply(m)
	return nil
}

func (c *conn) designReply(m proto.ClientMessage) {
	c.designMu.Lock()
	defer c.designMu.Unlock()
	reply, err := c.designDo(m)
	if err != nil {
		c.send(designError(m.ID, err))
		return
	}
	c.send(reply)
}

func (c *conn) designDo(m proto.ClientMessage) (any, error) {
	store := c.s.Design
	ack := proto.NewAck(m.ID)
	var r design.Result
	var err error
	switch m.Type {
	case "design.list":
		page, err := store.List(m.DesignCursor)
		if err != nil {
			return nil, err
		}
		return designList(m.ID, page), nil
	case "design.get":
		d, doc, err := store.Get(m.DesignID)
		if err != nil {
			return nil, err
		}
		return proto.DesignGet{Type: "design.get", ID: m.ID, Design: designSummary(d), Document: doc}, nil
	case "design.import":
		r, err = c.designImport(m)
	case "design.save":
		r, err = store.Save(m.DesignID, m.ExpectedContentRev, m.Document, design.Author{Kind: "user", Ref: c.designAuthor()})
	case "design.folder.create":
		r, err = store.CreateFolder(m.CreateID, m.Name, m.ExpectedCatalogVersion, m.DesignIDs)
	case "design.folder.rename":
		r, err = store.RenameFolder(m.FolderID, m.Name, m.ExpectedCatalogVersion)
	case "design.folder.delete":
		r, err = store.DeleteFolder(m.FolderID, m.ExpectedCatalogVersion)
	default:
		r, err = store.Move(m.DesignIDs, m.MoveFolderID, m.ExpectedCatalogVersion)
	}
	if err != nil {
		return nil, err
	}
	ack.DesignID, ack.FolderID, ack.ContentRev, ack.CatalogVersion = r.DesignID, r.FolderID, r.ContentRev, r.CatalogVersion
	return ack, nil
}

// designAuthor names who saved a revision by something that outlives the connection: the device, the owner token,
// or else this computer's owner.
func (c *conn) designAuthor() string {
	switch {
	case c.who.Device != "":
		return c.who.Device
	case c.who.TokenID != "":
		return "owner:" + c.who.TokenID
	}
	return "owner:" + c.s.HostID
}

// designImport saves the page a successful html_render call of the agent's chat produced. The same call twice is
// the same design, even once its file or chat is gone.
func (c *conn) designImport(m proto.ClientMessage) (design.Result, error) {
	store := c.s.Design
	if m.AgentID == "" || m.CallID == "" {
		return design.Result{}, design.ErrInvalid
	}
	if r, ok, err := store.ByOrigin(m.AgentID, m.CallID); ok || err != nil {
		return r, err
	}
	path, title, cwd, ok := c.renderedPage(m.AgentID, m.CallID)
	if !ok {
		return design.Result{}, errNoPage
	}
	read, err := fsview.ReadPage(path, design.MaxDocument+1)
	if err != nil {
		return design.Result{}, errNoPage
	}
	switch {
	case read.Kind == "tooLarge" || read.Truncated || read.Size > design.MaxDocument:
		return design.Result{}, design.ErrTooLarge
	case read.Kind == "binary":
		return design.Result{}, errNotUTF8
	case read.Kind != "text" || read.Text == nil:
		return design.Result{}, errNoPage
	}
	if c.s.Registry == nil {
		return design.Result{}, design.ErrNoProject
	}
	project, _, ok := worktree.Belong(c.s.Registry.Load(), cwd)
	if !ok {
		return design.Result{}, design.ErrNoProject
	}
	return store.Import(design.Import{AgentID: m.AgentID, CallID: m.CallID, ProjectID: project, Title: title, HTML: []byte(*read.Text)})
}

// renderedPage is the page, its title and the folder of the chat that rendered it with the call, from the live
// timeline or, for a session no longer running, the one pocketd kept.
func (c *conn) renderedPage(agentID, callID string) (path, title, cwd string, ok bool) {
	if a, err := c.s.Agents.Get(agentID); err == nil {
		path, title, ok = a.Timeline.RenderedCall(callID)
		return path, title, a.Summary().Cwd, ok
	}
	if c.s.Orch == nil {
		return "", "", "", false
	}
	items, _ := c.s.Orch.Store().Items(agentID)
	if path, title, ok = timeline.RenderedCall(items, callID); !ok {
		return "", "", "", false
	}
	if sess, err := c.s.Orch.Store().Session(agentID); err == nil && sess != nil {
		cwd = sess.Cwd
	}
	return path, title, cwd, true
}

// agentCwd is the folder of a chat, running or kept.
func (c *conn) agentCwd(agentID string) (string, bool) {
	if a, err := c.s.Agents.Get(agentID); err == nil {
		return a.Summary().Cwd, true
	}
	if c.s.Orch == nil {
		return "", false
	}
	if sess, err := c.s.Orch.Store().Session(agentID); err == nil && sess != nil {
		return sess.Cwd, true
	}
	return "", false
}

func designSummary(d design.Summary) proto.DesignSummary {
	return proto.DesignSummary{ID: d.ID, ProjectID: d.ProjectID, FolderID: d.FolderID, Title: d.Title, ContentRev: d.ContentRev,
		OriginHostID: d.OriginHostID, CreatedAt: d.CreatedAt, UpdatedAt: d.UpdatedAt}
}

func designList(id string, p design.Page) proto.DesignList {
	out := proto.DesignList{Type: "design.list", ID: id, CatalogVersion: p.CatalogVersion, NextCursor: p.Next,
		Folders: make([]proto.DesignFolder, len(p.Folders)), Designs: make([]proto.DesignSummary, len(p.Designs))}
	for i, f := range p.Folders {
		out.Folders[i] = proto.DesignFolder{ID: f.ID, Name: f.Name, CreatedAt: f.CreatedAt}
	}
	for i, d := range p.Designs {
		out.Designs[i] = designSummary(d)
	}
	return out
}

func designError(id string, err error) proto.Error {
	code := ""
	switch {
	case errors.Is(err, design.ErrInvalid), errors.Is(err, errNotUTF8):
		code = proto.CodeDesignInvalid
	case errors.Is(err, design.ErrNotFound):
		code = proto.CodeDesignNotFound
	case errors.Is(err, design.ErrForbidden):
		code = proto.CodeDesignForbidden
	case errors.Is(err, design.ErrConflict):
		code = proto.CodeDesignConflict
	case errors.Is(err, design.ErrTooLarge):
		code = proto.CodeDesignTooLarge
	case errors.Is(err, design.ErrNoProject):
		code = proto.CodeDesignNoProject
	case errors.Is(err, errNoPage):
		code = proto.CodeDesignNoPage
	default:
		log.Printf("design: request %s failed: %.200v", id, err)
		return proto.NewError(id, "Something went wrong with that design; try again")
	}
	return proto.NewErrorCode(id, code, err.Error())
}
