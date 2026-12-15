//go:build !linux && !darwin

package preview

import (
	"context"
	"net"
)

// Serve starts nothing here: a host's pages open only on Linux and macOS.
func Serve(context.Context, func() (net.Conn, error)) (int, *[32]byte, error) { return 0, nil, nil }
