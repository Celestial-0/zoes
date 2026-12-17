package proto

// BotChat is one of a bot's Home chats in a bot.timeline page: where it starts, a "New chat" break goes. Item ids and
// seqs are its own.
type BotChat struct {
	AgentID   string `json:"agentId"`
	StartedAt int64  `json:"startedAt"`
	Items     []Item `json:"items"`
}

// BotTimeline answers bot.timeline: a page of the bot's chat across its Home chats, oldest first.
type BotTimeline struct {
	Type     string    `json:"type"`
	ID       string    `json:"id"`
	BotID    string    `json:"botId"`
	Chats    []BotChat `json:"chats"`
	HasOlder bool      `json:"hasOlder"`
}

func NewBotTimeline(id, botID string, chats []BotChat, hasOlder bool) BotTimeline {
	if chats == nil {
		chats = []BotChat{}
	}
	return BotTimeline{"bot.timeline", id, botID, chats, hasOlder}
}

// The filters of bot.library. Pins show under LibraryAll only.
const (
	LibraryAll    = "all"
	LibraryImages = "images"
	LibraryLinks  = "links"
	LibraryFiles  = "files"
)

var LibraryFilters = []string{LibraryAll, LibraryImages, LibraryLinks, LibraryFiles}

// LibraryEntry is something kept from a bot's chat: an image, link, file or pin, from item ItemID of Home chat
// AgentID. ID orders nothing: it names the entry the next page starts after.
type LibraryEntry struct {
	ID      int64  `json:"id"`
	Kind    string `json:"kind"`
	Title   string `json:"title"`
	URL     string `json:"url,omitempty"`
	FileID  string `json:"fileId,omitempty"`
	At      int64  `json:"at"`
	AgentID string `json:"agentId"`
	ItemID  string `json:"itemId"`
}

// BotLibrary answers bot.library.
type BotLibrary struct {
	Type    string         `json:"type"`
	ID      string         `json:"id"`
	BotID   string         `json:"botId"`
	Entries []LibraryEntry `json:"entries"`
	HasMore bool           `json:"hasMore"`
}

func NewBotLibrary(id, botID string, entries []LibraryEntry, more bool) BotLibrary {
	return BotLibrary{"bot.library", id, botID, orEmpty(entries), more}
}

// BotAttachmentDone answers the last chunk of a bot.attachment.put: the file agent.prompt may now name.
type BotAttachmentDone struct {
	Type   string `json:"type"`
	ID     string `json:"id"`
	BotID  string `json:"botId"`
	FileID string `json:"fileId"`
}

func NewBotAttachmentDone(id, botID, fileID string) BotAttachmentDone {
	return BotAttachmentDone{"bot.attachment.done", id, botID, fileID}
}

// BotsStopped answers bot.stop and bots.stop: the turns and workers it stopped, and the queued workers it cancelled.
type BotsStopped struct {
	Type    string `json:"type"`
	ID      string `json:"id"`
	Turns   int    `json:"turns"`
	Workers int    `json:"workers"`
	Queued  int    `json:"queued"`
}

func NewBotsStopped(id string, turns, workers, queued int) BotsStopped {
	return BotsStopped{"bots.stopped", id, turns, workers, queued}
}

const (
	FlagSkippedTest    = "skipped-test"
	FlagOutsideFolders = "outside-folders"
)

// ProofFlag is something to look at before merging: a test the PR skips, or the files outside the bot's folders.
type ProofFlag struct {
	Kind  string   `json:"kind"`
	Text  string   `json:"text,omitempty"`
	Paths []string `json:"paths,omitempty"`
}

type ProofPR struct {
	PRRef
	Title string `json:"title"`
	URL   string `json:"url"`
	Base  string `json:"base"`
	Head  string `json:"head"`
}

// BotProof answers bot.proof: what to check before merging the worker's PR, with gh.pr.merge on Tree. With a Problem
// (missing, signedOut, noRemote, noPR or failed) only the PR is known, if that.
type BotProof struct {
	Commit   string      `json:"commit,omitempty"`
	Revision string      `json:"revision,omitempty"`
	Gate     string      `json:"gate,omitempty"`
	Patches  []ProofFile `json:"patches,omitempty"`
	Merged   bool        `json:"merged,omitempty"`

	Type      string      `json:"type"`
	ID        string      `json:"id"`
	BotID     string      `json:"botId"`
	TaskID    string      `json:"taskId"`
	Tree      string      `json:"tree,omitempty"`
	Problem   string      `json:"problem,omitempty"`
	PR        *ProofPR    `json:"pr,omitempty"`
	Checks    *Checks     `json:"checks,omitempty"`
	Mergeable string      `json:"mergeable,omitempty"`
	Behind    int         `json:"behind"`
	Diff      *WorkDiff   `json:"diff,omitempty"`
	Flags     []ProofFlag `json:"flags"`
}

func NewBotProof(id, botID, taskID string, p BotProof) BotProof {
	p.Type, p.ID, p.BotID, p.TaskID, p.Flags = "bot.proof", id, botID, taskID, orEmpty(p.Flags)
	return p
}

// BotNotice tells the owner what pocketd did for a bot beside the answer they gave, as saving a command it may run.
type BotNotice struct {
	Type  string `json:"type"`
	BotID string `json:"botId"`
	Text  string `json:"text"`
}

func NewBotNotice(botID, text string) BotNotice { return BotNotice{"bot.notice", botID, text} }

type ProofFile struct {
	Name      string `json:"filename"`
	Previous  string `json:"previous_filename,omitempty"`
	Patch     string `json:"patch,omitempty"`
	Status    string `json:"status,omitempty"`
	Additions int    `json:"additions"`
	Deletions int    `json:"deletions"`
}
