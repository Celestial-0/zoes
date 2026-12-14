package preview

import (
	"net"
	"net/netip"
	"os"
	"strconv"
	"strings"

	"pocketd/internal/ports"
)

// sameUser is whether the process at the other end of c runs as this user.
func sameUser(c net.Conn) bool { return ownedBy(c, os.Getuid(), os.ReadFile) }

// ownedBy is whether the /proc/net/tcp and tcp6 that read returns list c's socket under uid.
func ownedBy(c net.Conn, uid int, read func(string) ([]byte, error)) bool {
	remote, ok := c.RemoteAddr().(*net.TCPAddr)
	local, lok := c.LocalAddr().(*net.TCPAddr)
	if !ok || !lok {
		return false
	}
	for _, f := range []string{"/proc/net/tcp", "/proc/net/tcp6"} {
		b, err := read(f)
		if err != nil {
			continue
		}
		if found, ok := socketUID(b, unmapped(remote.AddrPort()), unmapped(local.AddrPort())); ok {
			return found == uid
		}
	}
	return false
}

// socketUID is the uid of the socket at local that is connected to remote, read from the text of /proc/net/tcp or tcp6.
func socketUID(table []byte, local, remote netip.AddrPort) (int, bool) {
	for line := range strings.Lines(string(table)) {
		f := strings.Fields(line)
		if len(f) < 8 {
			continue
		}
		l, lok := procAddrPort(f[1])
		r, rok := procAddrPort(f[2])
		if !lok || !rok || l != local || r != remote {
			continue
		}
		uid, err := strconv.Atoi(f[7])
		return uid, err == nil
	}
	return 0, false
}

func procAddrPort(s string) (netip.AddrPort, bool) {
	host, port, _ := strings.Cut(s, ":")
	n, err := strconv.ParseUint(port, 16, 16)
	addr, ok := ports.ProcAddr(host)
	return netip.AddrPortFrom(addr, uint16(n)), err == nil && ok
}

// unmapped is ap with an IPv4-mapped address as plain IPv4, as /proc/net prints a socket's.
func unmapped(ap netip.AddrPort) netip.AddrPort {
	return netip.AddrPortFrom(ap.Addr().Unmap(), ap.Port())
}
