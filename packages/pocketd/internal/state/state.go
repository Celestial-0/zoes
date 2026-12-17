// Package state keeps what pocketd needs to bring its Terminals back after a
// restart. It never holds a title, env, argv or conversation text.
package state

import (
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"strings"

	"pocketd/internal/atomicfile"
	"pocketd/internal/bots"
)

const Version = 1

type Launch struct {
	Access string `json:"access"`
	Plan   bool   `json:"plan,omitempty"`
	Model  string `json:"model,omitempty"`
	Effort string `json:"effort,omitempty"`
	// Options are the model's own settings, by the agent's id for each, as Cursor's "fast".
	Options map[string]string `json:"options,omitempty"`
	// Bot is who a claude runs as: its run, read back from the preamble file in its argv.
	Bot *bots.Bot `json:"bot,omitempty"`
}

// RunBot is who a run is, from pocketd's store; serve sets it. nil reads a run back with its id alone.
var RunBot func(run string) *bots.Bot

// PreviousChat remembers one native session per provider. Only a cursor
// and native identifiers are saved here. Content lives in the timeline.
type PreviousChat struct {
	Provider     string `json:"provider"`
	Conversation string `json:"conversation"`
	Account      string `json:"account,omitempty"`
	Transcript   string `json:"transcript,omitempty"`
	After        int64  `json:"after"`
	Used         int64  `json:"used,omitempty"`
	Window       int64  `json:"window,omitempty"`
	Cwd          string `json:"cwd"`
}

type Terminal struct {
	Previous          map[string]PreviousChat `json:"previousChats,omitempty"`
	SwitchingProvider bool                    `json:"-"`

	TerminalID     string  `json:"terminalId"`
	LaunchDir      string  `json:"launchDir"`
	Cols           int     `json:"cols"`
	Rows           int     `json:"rows"`
	Provider       string  `json:"provider,omitempty"`
	ConversationID string  `json:"conversationId,omitempty"`
	TranscriptPath string  `json:"transcriptPath,omitempty"`
	Launch         *Launch `json:"launch,omitempty"`
	AgentID        string  `json:"agentId,omitempty"`
	CreatedAt      int64   `json:"createdAt,omitempty"`
	Status         string  `json:"status,omitempty"`
	Failed         bool    `json:"failed,omitempty"`
	Pinned         bool    `json:"pinned,omitempty"`
	Origin         string  `json:"origin,omitempty"`
	Local          string  `json:"local,omitempty"`
	// Account is the managed account the agent ran on; empty is the built-in login.
	Account string `json:"account,omitempty"`
	// Typed is whether the user started the agent in a shell, rather than Pocket.
	Typed bool `json:"typed,omitempty"`
	// Chat is whether the agent ran behind `pocketd pipe`, driven only by the chat.
	Chat bool `json:"chat,omitempty"`
	// KeepAccess resumes Full as Full: the agent moves to another account
	// while it runs, rather than coming back from a restart.
	KeepAccess bool `json:"-"`
	// ResumeAt is the message a restart resumes the conversation at, dropping every turn after it, as a rewind
	// does. It is never saved: a later restart resumes the conversation as it is.
	ResumeAt string `json:"-"`
	// Fresh has a restart start a new conversation under ConversationID rather than resume one, as a rewind of a
	// conversation's first prompt does. Never saved.
	Fresh bool `json:"-"`
}

type File struct {
	Version   int        `json:"version"`
	Terminals []Terminal `json:"terminals"`
}

func Path(home string) string { return filepath.Join(home, "state", "terminals.json") }

// Load reads the file at path; a missing one is empty. A file it can't use is
// renamed to .bad, so the next save doesn't erase it, and Load reports why.
func Load(path string) (File, error) {
	raw, err := os.ReadFile(path)
	if errors.Is(err, fs.ErrNotExist) {
		return File{Version: Version}, nil
	}
	var f File
	if err == nil {
		err = json.Unmarshal(raw, &f)
	}
	if err == nil && f.Version != Version {
		err = fmt.Errorf("version %d, want %d", f.Version, Version)
	}
	if err != nil {
		err = fmt.Errorf("state %s: %w", path, err)
		if rerr := os.Rename(path, path+".bad"); rerr != nil {
			err = errors.Join(err, rerr)
		}
		return File{Version: Version}, err
	}
	return f, nil
}

// Restoring is what a restart brings back: the sessions stored, plus the
// shells in file, which aren't sessions. found says file was on disk. A file
// whose sessions differ from those stored was written by a pocketd without the
// store, before an upgrade or after a downgrade, so it is taken whole and
// fromFile says the store should take it in.
func Restoring(file File, found bool, stored []Terminal) (f File, fromFile bool) {
	var shells, sessions []Terminal
	for _, e := range file.Terminals {
		if e.AgentID == "" {
			shells = append(shells, e)
		} else {
			sessions = append(sessions, e)
		}
	}
	byTerminal := func(a, b Terminal) int { return strings.Compare(a.TerminalID, b.TerminalID) }
	stored = slices.Clone(stored)
	slices.SortFunc(stored, byTerminal)
	slices.SortFunc(sessions, byTerminal)
	if found && !reflect.DeepEqual(sessions, stored) && (len(sessions) > 0 || len(stored) > 0) {
		return file, true
	}
	f = File{Version: Version, Terminals: slices.Concat(shells, stored)}
	slices.SortFunc(f.Terminals, byTerminal)
	return f, false
}

// Save replaces the file at path whole, so a crash leaves the old one or the new one.
func Save(path string, f File) error {
	raw, err := json.MarshalIndent(f, "", "  ")
	if err != nil {
		return err
	}
	return write(path, raw)
}

func write(path string, raw []byte) error {
	if err := os.MkdirAll(filepath.Dir(path), 0o700); err != nil {
		return err
	}
	return atomicfile.Write(path, raw, 0o600)
}
