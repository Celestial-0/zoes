package main

import (
	"encoding/json"
	"errors"
	"io"
	"os"

	"pocketd/internal/hostlink"
	"pocketd/internal/ops"
)

func linkServe(sock, id string, in io.Reader, out io.Writer) error {
	if !hostlink.ValidID(id) {
		return errors.New("invalid link id")
	}
	if command := os.Getenv("SSH_ORIGINAL_COMMAND"); command != "pocketd link" && command != "true" {
		return errors.New("Only framed task requests are allowed")
	}
	conn, err := ops.Dial(sock)
	if err != nil {
		return err
	}
	defer conn.Close()
	var request hostlink.Request
	if err := hostlink.ReadFrame(in, &request); err != nil {
		return err
	}
	go func() {
		var extra [1]byte
		_, _ = in.Read(extra[:])
		_ = conn.Close()
	}()
	b, err := json.Marshal(request)
	if err != nil {
		return err
	}
	if err = conn.Send(ops.Msg{Op: "link.task", Key: id, Data: b}); err != nil {
		return err
	}
	r, err := conn.Recv()
	if err != nil {
		return err
	}
	var reply hostlink.Reply
	if r.Ev == "error" {
		reply.Error = r.Error
	} else if err := json.Unmarshal(r.Data, &reply); err != nil {
		return err
	}
	return hostlink.WriteFrame(out, reply)
}
