package proto

import (
	"maps"
	"slices"
)

// CapDesign gates the design.* verbs and design.changed. pocketd offers it to an owner connection only while the
// design store is open.
const CapDesign = "design.v1"

func init() { ServerCaps = append(ServerCaps, CapDesign) }

const (
	// CodeDesignConflict: expectedCatalogVersion or expectedContentRev is stale, or a list cursor is from an older catalog.
	CodeDesignConflict = "design_conflict"
	// CodeDesignInvalid: a bad name, duplicate or reserved name, bad id, or an empty or oversized batch.
	CodeDesignInvalid  = "design_invalid"
	CodeDesignNotFound = "design_not_found"
	// CodeDesignTooLarge: the document is over MaxDesignDocument.
	CodeDesignTooLarge = "design_too_large"
	// CodeDesignNoProject: the origin's folder is in no registered project.
	CodeDesignNoProject = "design_no_project"
	// CodeDesignNoPage: the agent's timeline has no successful html_render result for that call.
	CodeDesignNoPage = "design_no_page"
	// CodeDesignForbidden: design.bind named a design outside the chat's project, or one whose project or host is gone.
	CodeDesignForbidden = "design_forbidden"
)

// MaxDesignDocument is the most bytes of HTML a design's revision holds, decoded.
const MaxDesignDocument = 512 << 10

// maxDesignWire bounds what decode reads of a document, so a document just over the limit reaches the store and is
// refused there as design_too_large, not as a malformed message.
const maxDesignWire = 1 << 20

const maxCatalogVersion = 1<<53 - 1

var designVerbs = map[string]verbDecoder{
	"design.list": func(f fields, m *ClientMessage) bool { return f.optionalString("cursor", &m.DesignCursor) },
	"design.get":  func(f fields, m *ClientMessage) bool { return f.get("designId", &m.DesignID) },
	"design.import": func(f fields, m *ClientMessage) bool {
		return f.get("agentId", &m.AgentID) && f.get("callId", &m.CallID)
	},
	"design.save": func(f fields, m *ClientMessage) bool {
		return f.get("designId", &m.DesignID) && f.designInt("expectedContentRev", &m.ExpectedContentRev) && f.bytes("document", &m.Document, maxDesignWire)
	},
	"design.folder.create": func(f fields, m *ClientMessage) bool {
		return f.get("createId", &m.CreateID) && f.get("name", &m.Name) && f.designInt("expectedCatalogVersion", &m.ExpectedCatalogVersion) && f.optionalList("designIds", &m.DesignIDs)
	},
	"design.folder.rename": func(f fields, m *ClientMessage) bool {
		return f.get("folderId", &m.FolderID) && f.get("name", &m.Name) && f.designInt("expectedCatalogVersion", &m.ExpectedCatalogVersion)
	},
	"design.folder.delete": func(f fields, m *ClientMessage) bool {
		return f.get("folderId", &m.FolderID) && f.designInt("expectedCatalogVersion", &m.ExpectedCatalogVersion)
	},
	"design.move": func(f fields, m *ClientMessage) bool {
		// A missing folderId is malformed; an explicit null files the designs in no folder.
		if !f.has("folderId") || !f.stringList("designIds", &m.DesignIDs) || !f.designInt("expectedCatalogVersion", &m.ExpectedCatalogVersion) {
			return false
		}
		if string(f["folderId"]) == "null" {
			return true
		}
		m.MoveFolderID = new(string)
		return f.get("folderId", m.MoveFolderID)
	},
}

func (f fields) designInt(key string, dst *int64) bool {
	var n int
	if !f.integer(key, &n, 0, maxCatalogVersion) {
		return false
	}
	*dst = int64(n)
	return true
}

// DesignVerbs are the verbs CapDesign adds.
func DesignVerbs() []string { return slices.Sorted(maps.Keys(designVerbs)) }

type DesignFolder struct {
	ID        string `json:"id"`
	Name      string `json:"name"`
	CreatedAt int64  `json:"createdAt"`
}

// DesignSummary is a design without its document. ProjectID is null once its project was removed, FolderID when it is
// Unfiled.
type DesignSummary struct {
	ID           string  `json:"id"`
	ProjectID    *string `json:"projectId"`
	FolderID     *string `json:"folderId"`
	Title        string  `json:"title"`
	ContentRev   int64   `json:"contentRev"`
	OriginHostID string  `json:"originHostId"`
	CreatedAt    int64   `json:"createdAt"`
	UpdatedAt    int64   `json:"updatedAt"`
}

// DesignList answers design.list: every folder, and a page of at most 100 designs. NextCursor is absent on the last.
type DesignList struct {
	Type           string          `json:"type"`
	ID             string          `json:"id"`
	CatalogVersion int64           `json:"catalogVersion"`
	Folders        []DesignFolder  `json:"folders"`
	Designs        []DesignSummary `json:"designs"`
	NextCursor     string          `json:"nextCursor,omitempty"`
}

// DesignGet answers design.get. Document is base64 in JSON.
type DesignGet struct {
	Type     string        `json:"type"`
	ID       string        `json:"id"`
	Design   DesignSummary `json:"design"`
	Document []byte        `json:"document"`
}

// DesignChanged goes to owner connections after a commit. DesignID and ContentRev are set only when a design's
// content changed. It never carries HTML.
type DesignChanged struct {
	Type           string `json:"type"`
	CatalogVersion int64  `json:"catalogVersion"`
	DesignID       string `json:"designId,omitempty"`
	ContentRev     int64  `json:"contentRev,omitempty"`
}

func NewDesignChanged(version int64, designID string, rev int64) DesignChanged {
	return DesignChanged{"design.changed", version, designID, rev}
}
