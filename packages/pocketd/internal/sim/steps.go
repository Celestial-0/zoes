package sim

import (
	"cmp"
	"encoding/json"
	"errors"
	"fmt"
	"math"
	"slices"
	"strings"

	"github.com/mingo023/zoes-device/device"
)

// Step is one thing a test does. A tap is on what was there and not on a place, so it works where the screen is another
// size; the place is for what has no name.
type Step struct {
	// Do is tap, hold, swipe, type, press, key, rotate, open, or see, which only looks for On.
	Do string  `json:"do"`
	On *Target `json:"on,omitempty"`
	X  float64 `json:"x,omitempty"`
	Y  float64 `json:"y,omitempty"`
	X2 float64 `json:"x2,omitempty"`
	Y2 float64 `json:"y2,omitempty"`
	// MS is how long a finger took.
	MS int `json:"ms,omitempty"`
	// Text is what is typed, the button pressed, the way it is turned or the app opened.
	Text string `json:"text,omitempty"`
	// Keys are held together.
	Keys []string `json:"keys,omitempty"`
	// Secret is a tap on a field that hides what is typed in it, or the typing there, which is then told to no one.
	Secret bool `json:"secret,omitempty"`
	// Say is the step in words.
	Say string `json:"say"`
}

// short is what a target is called in a step.
func (t Target) short() string {
	id := t.ID[strings.LastIndexAny(t.ID, "/:")+1:]
	return clip(cmp.Or(strings.TrimSpace(t.Label), strings.TrimSpace(t.Value), id))
}

// secret is whether what is typed in t isn't to be told, by what t is called. It is all there is to go by for a field
// the device doesn't say hides its text, and for a test recorded before devices said so.
func (t Target) secret() bool {
	says := strings.ToLower(t.Type + " " + t.Label + " " + t.ID + " " + t.Value)
	return strings.Contains(says, "secure") || strings.Contains(says, "passw") || strings.Contains(says, "senha")
}

// hides is whether a finger at x, y is on a field that hides what is typed in it, as the device says or by its name.
// A field with no name at all, as many a PIN's, is found here and not by under.
func hides(els []device.Element, x, y float64) bool {
	return slices.ContainsFunc(els, func(e device.Element) bool {
		f := e.Frame
		in := x >= f.X && x <= f.X+f.W && y >= f.Y && y <= f.Y+f.H && f.W*f.H <= wholePage
		return in && (e.Secure || targetOf(e).secret())
	})
}

func clip(v string) string {
	v = strings.Join(strings.Fields(v), " ")
	if r := []rune(v); len(r) > 60 {
		return string(r[:60]) + "…"
	}
	return v
}

// words says a step for the page and for agents.
func (st Step) words() string {
	on := fmt.Sprintf("%.0f%%, %.0f%%", st.X*100, st.Y*100)
	if st.On != nil {
		on = "“" + st.On.short() + "”"
	}
	switch st.Do {
	case "tap":
		return "Tap " + on
	case "hold":
		return "Hold " + on
	case "see":
		return "See " + on
	case "type":
		if st.Secret || st.On != nil && st.On.secret() {
			return "Type a secret"
		}
		return "Type “" + clip(st.Text) + "”"
	case "swipe":
		dx, dy := st.X2-st.X, st.Y2-st.Y
		way := "right"
		switch {
		case math.Abs(dy) > math.Abs(dx) && dy < 0:
			way = "up"
		case math.Abs(dy) > math.Abs(dx):
			way = "down"
		case dx < 0:
			way = "left"
		}
		return "Swipe " + way
	case "press":
		return "Press " + strings.ReplaceAll(st.Text, "_", " ")
	case "key":
		return "Press " + strings.Join(st.Keys, " + ")
	case "rotate":
		return "Turn to " + strings.ReplaceAll(st.Text, "_", " ")
	case "open":
		return "Open " + st.Text
	}
	return st.Do
}

// whole says whether a step that came from outside can be done.
func (st Step) whole() error {
	ok := true
	switch st.Do {
	case "tap", "hold", "swipe", "see":
	case "type", "press", "rotate", "open":
		ok = st.Text != ""
	case "key":
		ok = len(st.Keys) > 0
	default:
		ok = false
	}
	if !ok {
		return errors.New("Not something a test does")
	}
	return nil
}

func targetOf(e device.Element) *Target {
	return &Target{Type: e.Type, Label: e.Label, ID: e.ID, Value: e.Value, Frame: e.Frame}
}

// wholePage is how much of the screen an element covers to be what the rest is on, and not what a finger there means.
const wholePage = .5

// under is the thing a finger at x, y is meant for: the smallest there with a name.
func under(els []device.Element, x, y float64) *Target {
	var best *device.Element
	for i, e := range els {
		f := e.Frame
		if x < f.X || x > f.X+f.W || y < f.Y || y > f.Y+f.H || f.W*f.H > wholePage || targetOf(e).short() == "" {
			continue
		}
		if best == nil || f.W*f.H < best.Frame.W*best.Frame.H {
			best = &els[i]
		}
	}
	if best == nil {
		return nil
	}
	return targetOf(*best)
}

// plainly is a text as two platforms, or two states of one screen, would write it alike.
func plainly(v string) string { return strings.ToLower(strings.Join(strings.Fields(v), " ")) }

// find is the element that t is, however else the screen is laid out: the one that says the same, else the only one of
// its id. Of several it is the one of t's type, the nearest to where t was.
func find(els []device.Element, t Target) (device.Element, bool) {
	label, value := plainly(t.Label), plainly(t.Value)
	kind := func(v string) string { return strings.ToLower(v[strings.LastIndex(v, ".")+1:]) }
	var alike, same, ids []device.Element
	for _, e := range els {
		says := label != "" && plainly(e.Label) == label ||
			label == "" && value != "" && (plainly(e.Value) == value || plainly(e.Label) == value)
		if says {
			alike = append(alike, e)
			if kind(e.Type) == kind(t.Type) {
				same = append(same, e)
			}
		}
		if t.ID != "" && e.ID == t.ID {
			ids = append(ids, e)
		}
	}
	from := same
	if len(from) == 0 {
		from = alike
	}
	if len(from) == 0 && len(ids) == 1 {
		from = ids
	}
	if len(from) == 0 {
		return device.Element{}, false
	}
	mid := func(r device.Rect) (float64, float64) { return r.X + r.W/2, r.Y + r.H/2 }
	x, y := mid(t.Frame)
	far := func(e device.Element) float64 { ex, ey := mid(e.Frame); return math.Hypot(ex-x, ey-y) }
	return slices.MinFunc(from, func(a, b device.Element) int { return cmp.Compare(far(a), far(b)) }), true
}

// place is where on e a step on t goes: a row may do one thing on its left and another on its right.
func (st Step) place(e device.Element) (x, y float64) {
	in := func(v, at, size float64) float64 {
		if size <= 0 {
			return .5
		}
		return min(.95, max(.05, (v-at)/size))
	}
	was := st.On.Frame
	return e.Frame.X + in(st.X, was.X, was.W)*e.Frame.W, e.Frame.Y + in(st.Y, was.Y, was.H)*e.Frame.H
}

// add puts st at the end of steps. Typing goes on in the same step, and Backspace takes back a letter of it.
func add(steps []Step, st Step) []Step {
	if n := len(steps); n > 0 && steps[n-1].Do == "type" {
		last, goesOn := steps[n-1], true
		switch {
		case st.Do == "type":
			last.Text += st.Text
		case st.Do == "key" && slices.Equal(st.Keys, []string{"Backspace"}):
			r := []rune(last.Text)
			if last.Text = string(r[:len(r)-1]); last.Text == "" {
				return slices.Clone(steps[:n-1])
			}
		default:
			goesOn = false
		}
		if goesOn {
			last.Say = last.words()
			return append(slices.Clone(steps[:n-1]), last)
		}
	}
	if st.Do == "type" && st.On == nil {
		// The field is the last thing tapped.
		for _, p := range slices.Backward(steps) {
			if p.Do == "tap" {
				st.On, st.Secret = p.On, p.Secret
				break
			}
		}
	}
	st.Say = st.words()
	return append(slices.Clone(steps), st)
}

// stepOf is what an agent's call of a device tool is as a step, given the screen it was made on. Most calls only look.
func stepOf(tool string, args json.RawMessage, els []device.Element) (Step, bool) {
	var a struct {
		Label, ID                      string
		X, Y                           *float64
		FromX                          float64 `json:"from_x"`
		FromY                          float64 `json:"from_y"`
		ToX                            float64 `json:"to_x"`
		ToY                            float64 `json:"to_y"`
		MS                             int     `json:"duration_ms"`
		Text, Button, Orientation, App string
		Keys                           []string
	}
	if json.Unmarshal(args, &a) != nil {
		return Step{}, false
	}
	switch tool {
	case "device_tap":
		if a.Label == "" && a.ID == "" {
			if a.X == nil || a.Y == nil {
				return Step{}, false
			}
			return Step{Do: "tap", X: *a.X, Y: *a.Y, On: under(els, *a.X, *a.Y), Secret: hides(els, *a.X, *a.Y)}, true
		}
		st := Step{Do: "tap", On: &Target{Label: a.Label, ID: a.ID}}
		if e, ok := called(els, a.Label, a.ID); ok {
			st.On, st.X, st.Y, st.Secret = targetOf(e), e.Frame.X+e.Frame.W/2, e.Frame.Y+e.Frame.H/2, e.Secure
		}
		return st, true
	case "device_swipe":
		return Step{Do: "swipe", X: a.FromX, Y: a.FromY, X2: a.ToX, Y2: a.ToY, MS: a.MS}, true
	case "device_type":
		return Step{Do: "type", Text: a.Text}, a.Text != ""
	case "device_press":
		return Step{Do: "press", Text: a.Button}, true
	case "device_key":
		return Step{Do: "key", Keys: a.Keys}, true
	case "device_rotate":
		return Step{Do: "rotate", Text: a.Orientation}, true
	case "device_open_app":
		return Step{Do: "open", Text: a.App}, true
	}
	return Step{}, false
}

// called is the element device_tap takes for a label or an id.
func called(els []device.Element, label, id string) (device.Element, bool) {
	for _, is := range []func(device.Element) bool{
		func(e device.Element) bool { return id != "" && e.ID == id },
		func(e device.Element) bool { return label != "" && strings.EqualFold(e.Label, label) },
		func(e device.Element) bool {
			return label != "" && strings.Contains(strings.ToLower(e.Label), strings.ToLower(label))
		},
	} {
		if i := slices.IndexFunc(els, is); i >= 0 {
			return els[i], true
		}
	}
	return device.Element{}, false
}
