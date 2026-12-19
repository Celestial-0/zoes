package ops

import "context"

func (s *Server) voiceOp(ctx context.Context, op string) Msg {
	var text string
	var err error
	switch op {
	case "voice.check":
		err = s.Voice.Check(ctx)
	case "voice.start":
		err = s.Voice.Start(ctx)
	case "voice.heard":
		text = s.Voice.Heard()
	case "voice.stop":
		text, err = s.Voice.Stop(ctx)
	default:
		err = s.Voice.Cancel(ctx)
	}
	if err != nil {
		return Msg{Ev: "error", Error: err.Error()}
	}
	return Msg{Ev: "ok", Text: text}
}
