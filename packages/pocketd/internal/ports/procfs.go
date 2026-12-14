package ports

import (
	"bytes"
	"encoding/binary"
	"encoding/hex"
	"net/netip"
	"strconv"
	"strings"
)

const tcpListen = "0A"

// parseTCP reads /proc/net/tcp or tcp6: the listening sockets by inode, with no pid yet.
func parseTCP(b []byte) map[string]listener {
	out := map[string]listener{}
	for line := range strings.Lines(string(b)) {
		f := strings.Fields(line)
		if len(f) < 10 || f[3] != tcpListen {
			continue
		}
		host, port, _ := strings.Cut(f[1], ":")
		n, err := strconv.ParseUint(port, 16, 16)
		addr, ok := ProcAddr(host)
		if err == nil && ok {
			out[f[9]] = listener{port: int(n), addr: addr}
		}
	}
	return out
}

// ProcAddr decodes an address as /proc/net prints it: each 32-bit word in the machine's own byte order.
func ProcAddr(s string) (netip.Addr, bool) {
	b, err := hex.DecodeString(s)
	if err != nil || len(b)%4 != 0 {
		return netip.Addr{}, false
	}
	for i := 0; i < len(b); i += 4 {
		binary.NativeEndian.PutUint32(b[i:], binary.BigEndian.Uint32(b[i:]))
	}
	addr, ok := netip.AddrFromSlice(b)
	return addr.Unmap(), ok
}

// startTicks is field 22 of /proc/<pid>/stat, counted from after comm, which may hold spaces and parentheses.
func startTicks(stat []byte) (int64, bool) {
	f := strings.Fields(string(stat[bytes.LastIndexByte(stat, ')')+1:]))
	if len(f) < 20 {
		return 0, false
	}
	n, err := strconv.ParseInt(f[19], 10, 64)
	return n, err == nil
}

// bootTime is /proc/stat's btime, in unix seconds.
func bootTime(stat []byte) (int64, bool) {
	for line := range strings.Lines(string(stat)) {
		if v, ok := strings.CutPrefix(line, "btime "); ok {
			n, err := strconv.ParseInt(strings.TrimSpace(v), 10, 64)
			return n, err == nil
		}
	}
	return 0, false
}
