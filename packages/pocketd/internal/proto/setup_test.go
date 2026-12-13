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
