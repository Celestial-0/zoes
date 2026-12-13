//go:build !unix

package projectsetup

import "os/exec"

func ownGroup(*exec.Cmd) {}
