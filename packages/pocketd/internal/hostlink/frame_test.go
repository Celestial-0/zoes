package hostlink

import (
	"bytes"
	"encoding/binary"
	"testing"
)

func TestAHostCannotMakeTheDispatcherAllocateAnUnboundedFrame(t *testing.T) {
	for _, size := range []uint32{0, MaxFrame + 1, ^uint32(0)} {
		var b bytes.Buffer
		if err := binary.Write(&b, binary.BigEndian, size); err != nil {
			t.Fatal(err)
		}
		var request Request
		if err := ReadFrame(&b, &request); err == nil {
			t.Fatal("accepted frame size", size)
		}
	}
}

func TestTaskRequestsRoundTripThroughTheFraming(t *testing.T) {
	var b bytes.Buffer
	if err := WriteFrame(&b, Request{Verb: "follow", TaskID: "task-one"}); err != nil {
		t.Fatal(err)
	}
	var request Request
	if err := ReadFrame(&b, &request); err != nil || request.Verb != "follow" || request.TaskID != "task-one" {
		t.Fatalf("request %+v: %v", request, err)
	}
}
