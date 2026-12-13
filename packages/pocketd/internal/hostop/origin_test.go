package hostop

import "testing"

func TestAGitAddressLeavesItsCredentialsOnTheMachineThatHoldsIt(t *testing.T) {
	for input, want := range map[string]string{"https://user:token@github.com/me/app.git?access_token=secret": "https://github.com/me/app.git", "ssh://git:secret@github.com/me/app": "ssh://git@github.com/me/app", "git@github.com:me/app.git": "git@github.com:me/app.git"} {
		if got := publicOrigin(input); got != want {
			t.Fatal(got)
		}
	}
}
