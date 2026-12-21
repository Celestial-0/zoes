package sim

import (
	"testing"

	"github.com/mingo023/zoes-device/device"
)

func TestAThingIsFoundOnAnotherPlatformByWhatItSays(t *testing.T) {
	at := func(kind, label, id string, x, y float64) device.Element {
		return device.Element{Type: kind, Label: label, ID: id, Frame: device.Rect{X: x, Y: y, W: .1, H: .1}}
	}
	els := []device.Element{at("StaticText", "Delete", "", .1, .1), at("Button", "DELETE", "", .1, .8), at("Button", "Delete", "", .1, .2), at("Switch", "", "wifi", .5, .5)}
	for why, c := range map[string]struct {
		t    Target
		want int
	}{
		"the same kind, the nearest":     {Target{Type: "android.widget.Button", Label: "Delete", Frame: device.Rect{X: .1, Y: .7}}, 1},
		"its id, where the words differ": {Target{Type: "Switch", Label: "Wi-Fi on", ID: "wifi"}, 3},
		"another kind that says it":      {Target{Type: "Link", Label: " delete "}, 0},
	} {
		if e, found := find(els, c.t); !found || e != els[c.want] {
			t.Errorf("%s: %+v %v", why, e, found)
		}
	}
	if e, found := find(els, Target{Label: "Pay"}); found {
		t.Errorf("found %+v", e)
	}
}

func TestATapGoesToTheSamePartOfAThingOfAnotherSize(t *testing.T) {
	st := Step{X: .9, Y: .25, On: &Target{Frame: device.Rect{X: .5, Y: .2, W: .5, H: .1}}}
	x, y := st.place(device.Element{Frame: device.Rect{X: 0, Y: .6, W: 1, H: .2}})
	if x < .79 || x > .81 || y < .69 || y > .71 {
		t.Errorf("%v %v", x, y)
	}
}

func TestStepsAreSaidAsAPersonWould(t *testing.T) {
	for want, st := range map[string]Step{
		"Swipe up":                 {Do: "swipe", X: .5, Y: .8, X2: .45, Y2: .2},
		"Swipe left":               {Do: "swipe", X: .8, Y: .5, X2: .2, Y2: .5},
		"Tap 25%, 50%":             {Do: "tap", X: .25, Y: .5},
		"Tap “submit”":             {Do: "tap", On: &Target{ID: "dev.shop:id/submit"}},
		"Press ControlLeft + KeyA": {Do: "key", Keys: []string{"ControlLeft", "KeyA"}},
		"Press app switch":         {Do: "press", Text: "app_switch"},
		"Turn to landscape left":   {Do: "rotate", Text: "landscape_left"},
	} {
		if got := st.words(); got != want {
			t.Errorf("%q, want %q", got, want)
		}
	}
}

func TestAnAgentsTypingIsASecretWhereTheDeviceSaysTheFieldHidesIt(t *testing.T) {
	field := func(label string, secure bool, y float64) device.Element {
		return device.Element{Type: "android.widget.EditText", Label: label, Secure: secure, Enabled: true, Frame: device.Rect{X: .1, Y: y, W: .8, H: .06}}
	}
	els := []device.Element{{Type: "Screen", Label: "Lock", Frame: device.Rect{W: 1, H: 1}}, field("Name", false, .2), field("Code", true, .3), field("", true, .4)}
	for args, want := range map[string]string{
		`{"label":"Name"}`:    "Type “1234”",
		`{"label":"Code"}`:    "Type a secret",
		`{"x":0.5,"y":0.33}`:  "Type a secret",
		`{"x":0.5,"y":0.43}`:  "Type a secret",
		`{"x":0.5,"y":0.23}`:  "Type “1234”",
		`{"x":0.5,"y":0.93}`:  "Type “1234”",
		`{"label":"Missing"}`: "Type “1234”",
	} {
		tap, _ := stepOf("device_tap", []byte(args), els)
		typed, _ := stepOf("device_type", []byte(`{"text":"1234"}`), els)
		if got := said(add(add(nil, tap), typed)); got[len(got)-1] != want {
			t.Errorf("after a tap with %s: %q, not %q", args, got, want)
		}
	}
}
