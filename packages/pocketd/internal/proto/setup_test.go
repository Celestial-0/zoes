package proto

import (
	"encoding/json"
	"strings"
	"testing"
)

func TestSetupMessagesAreExactlyWhatTheDesktopDecodes(t *testing.T) {
	for want, msg := range map[string]any{
		`{"type":"project.setup.progress","requestId":"r1","step":"connect","state":"waiting"}`:                                        NewSetupProgress("r1", SetupConnect, SetupWaiting, 0),
		`{"type":"project.setup.progress","requestId":"r1","step":"clone","state":"done","bytes":14680064}`:                            NewSetupProgress("r1", SetupClone, SetupDone, 14680064),
		`{"type":"project.setup.done","requestId":"r1","projectId":"a1b2c3d4e5f60718","path":"/home/me/code/zoes"}`:                    NewSetupResult("r1", "a1b2c3d4e5f60718", "/home/me/code/zoes"),
		`{"type":"project.setup.failed","requestId":"r1","step":"connect","kind":"no-access","reason":"Repository not found."}`:        NewSetupFailure("r1", SetupConnect, SetupNoAccess, "Repository not found."),
		`{"type":"project.setup.failed","requestId":"r1","kind":"other","reason":"/home/me/code/zoes already exists and isn't empty"}`: NewSetupFailure("r1", "", SetupOther, "/home/me/code/zoes already exists and isn't empty"),
		`{"type":"project.setup.cancelled","requestId":"r1"}`:                                                                          NewSetupCancelled("r1"),
		`{"type":"project.setup.checked","requestId":"r1","access":"ok","reason":""}`:                                                  NewSetupChecked("r1", SetupAccessOK, ""),
		`{"type":"project.setup.checked","requestId":"r1","access":"no-access","reason":"Repository not found."}`:                      NewSetupChecked("r1", SetupNoAccess, "Repository not found."),
		`{"type":"project.ignored","id":"i1","files":[{"path":".env","size":12,"default":true},{"path":"config/dev.json","size":2}]}`:  NewProjectIgnored("i1", []IgnoredFile{{".env", 12, true}, {"config/dev.json", 2, false}}),
		`{"type":"project.ignored","id":"i1","files":[]}`:                                                                              NewProjectIgnored("i1", nil),
	} {
		raw, err := json.Marshal(msg)
		if err != nil || string(raw) != want {
			t.Errorf("got %s, %v\nwant %s", raw, err, want)
		}
	}
}

func TestSetupRequestsDecodeToTheirFields(t *testing.T) {
	m, err := DecodeClient([]byte(`{"type":"project.setup","id":"1","requestId":"r1","origin":"git@github.com:o/r.git","path":"~/code/r","branch":"main"}`))
	if err != nil || m.RequestID != "r1" || m.Origin != "git@github.com:o/r.git" || m.Path != "~/code/r" || m.Branch != "main" {
		t.Errorf("%+v, %v", m, err)
	}
	m, err = DecodeClient([]byte(`{"type":"project.unbundle","id":"1","requestId":"r1","bundle":"/tmp/x.bundle","origin":"git@github.com:o/r.git"}`))
	if err != nil || m.Bundle != "/tmp/x.bundle" || m.Path != "" || m.Branch != "" {
		t.Errorf("%+v, %v", m, err)
	}
	m, err = DecodeClient([]byte(`{"type":"project.setup.cancel","id":"1","requestId":"r1"}`))
	if err != nil || m.RequestID != "r1" {
		t.Errorf("%+v, %v", m, err)
	}
}

func TestSetupRequestsNeedTheirRequiredFields(t *testing.T) {
	long := strings.Repeat("x", 65)
	for _, raw := range []string{
		`{"type":"project.setup","id":"1","origin":"o"}`,
		`{"type":"project.setup","id":"1","requestId":"","origin":"o"}`,
		`{"type":"project.setup","id":"1","requestId":"r1"}`,
		`{"type":"project.setup","id":"1","requestId":"r1","origin":""}`,
		`{"type":"project.setup","id":"1","requestId":"r1","origin":"o","path":1}`,
		`{"type":"project.setup","id":"1","requestId":"r1","origin":"o","branch":null}`,
		`{"type":"project.setup","requestId":"r1","origin":"o"}`,
		`{"type":"project.setup","id":"1","requestId":"` + long + `","origin":"o"}`,
		`{"type":"project.unbundle","id":"1","requestId":"r1","origin":"o"}`,
		`{"type":"project.unbundle","id":"1","requestId":"r1","bundle":"/b"}`,
		`{"type":"project.setup.cancel","id":"1"}`,
	} {
		if _, err := DecodeClient([]byte(raw)); err != ErrMalformed {
			t.Errorf("%s: got %v, want ErrMalformed", raw, err)
		}
	}
}

func TestSetupFilesAndChecksDecodeToTheirFields(t *testing.T) {
	m, err := DecodeClient([]byte(`{"type":"project.setup","id":"1","requestId":"r1","origin":"o","files":"/home/me/.zoes/handoff/r1.files"}`))
	if err != nil || m.StageDir != "/home/me/.zoes/handoff/r1.files" {
		t.Errorf("%+v, %v", m, err)
	}
	m, err = DecodeClient([]byte(`{"type":"project.unbundle","id":"1","requestId":"r1","bundle":"/b","origin":"o","files":"/f"}`))
	if err != nil || m.StageDir != "/f" {
		t.Errorf("%+v, %v", m, err)
	}
	m, err = DecodeClient([]byte(`{"type":"project.setup","id":"1","requestId":"r1","origin":"o"}`))
	if err != nil || m.StageDir != "" {
		t.Errorf("%+v, %v", m, err)
	}
	m, err = DecodeClient([]byte(`{"type":"project.setup.check","id":"1","requestId":"r1","origin":"git@github.com:o/r.git"}`))
	if err != nil || m.RequestID != "r1" || m.Origin != "git@github.com:o/r.git" {
		t.Errorf("%+v, %v", m, err)
	}
	m, err = DecodeClient([]byte(`{"type":"project.ignored.list","id":"1","path":"/w/app"}`))
	if err != nil || m.ID != "1" || m.Path != "/w/app" {
		t.Errorf("%+v, %v", m, err)
	}
}

func TestSetupFilesAndChecksNeedTheirRequiredFields(t *testing.T) {
	long := strings.Repeat("x", 65)
	for _, raw := range []string{
		`{"type":"project.setup","id":"1","requestId":"r1","origin":"o","files":1}`,
		`{"type":"project.setup","id":"1","requestId":"r1","origin":"o","files":null}`,
		`{"type":"project.unbundle","id":"1","requestId":"r1","bundle":"/b","origin":"o","files":["/f"]}`,
		`{"type":"project.setup.check","id":"1","origin":"o"}`,
		`{"type":"project.setup.check","id":"1","requestId":"r1"}`,
		`{"type":"project.setup.check","id":"1","requestId":"r1","origin":""}`,
		`{"type":"project.setup.check","requestId":"r1","origin":"o"}`,
		`{"type":"project.setup.check","id":"1","requestId":"` + long + `","origin":"o"}`,
		`{"type":"project.ignored.list","id":"1"}`,
		`{"type":"project.ignored.list","id":"1","path":""}`,
		`{"type":"project.ignored.list","path":"/w"}`,
	} {
		if _, err := DecodeClient([]byte(raw)); err != ErrMalformed {
			t.Errorf("%s: got %v, want ErrMalformed", raw, err)
		}
	}
}
