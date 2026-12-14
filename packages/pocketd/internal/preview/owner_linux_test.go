package preview

import (
	"encoding/binary"
	"net"
	"net/netip"
	"os"
	"testing"
)

const tcp = `  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 0100007F:1435 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 41001 1 0000000000000000 100 0 0 10 0
   1: 0100007F:A2C2 0100007F:1435 01 00000000:00000000 00:00000000 00000000  1000        0 41002 1 0000000000000000 20 4 30 10 -1
   2: 0100007F:A2C3 0100007F:1435 01 00000000:00000000 00:00000000 00000000   998        0 41003 1 0000000000000000 20 4 30 10 -1
`

const tcp6 = `  sl  local_address                         remote_address                        st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 0000000000000000FFFF00000100007F:A2C4 0000000000000000FFFF00000100007F:1435 01 00000000:00000000 00:00000000 00000000   997        0 41004 1 0000000000000000 20 4 30 10 -1
   1: 00000000000000000000000001000000:A2C5 00000000000000000000000001000000:1435 01 00000000:00000000 00:00000000 00000000   996        0 41005 1 0000000000000000 20 4 30 10 -1
`

func needLittleEndian(t *testing.T) {
	t.Helper()
	if binary.NativeEndian.Uint16([]byte{1, 0}) != 1 {
		t.Skip("the fixtures are a little-endian kernel's")
	}
}

func TestTheSocketConnectedToTheProxyNamesItsUser(t *testing.T) {
	needLittleEndian(t)
	proxy := netip.MustParseAddrPort("127.0.0.1:5173")
	for client, want := range map[string]int{"127.0.0.1:41666": 1000, "127.0.0.1:41667": 998} {
		uid, ok := socketUID([]byte(tcp), netip.MustParseAddrPort(client), proxy)
		if !ok || uid != want {
			t.Errorf("%s: got %d %v, want %d", client, uid, ok, want)
		}
	}
}

func TestASocketOfAnotherConnectionOrNoneIsNotFound(t *testing.T) {
	needLittleEndian(t)
	for name, c := range map[string][2]string{
		"another remote port":  {"127.0.0.1:41666", "127.0.0.1:5174"},
		"another local port":   {"127.0.0.1:41668", "127.0.0.1:5173"},
		"the proxy's own side": {"127.0.0.1:5173", "127.0.0.1:41666"},
	} {
		if uid, ok := socketUID([]byte(tcp), netip.MustParseAddrPort(c[0]), netip.MustParseAddrPort(c[1])); ok {
			t.Errorf("%s: found uid %d", name, uid)
		}
	}
}

func TestAnIPv6SocketFindsItsUserWithAMappedAddressAsPlainIPv4(t *testing.T) {
	needLittleEndian(t)
	mapped := netip.MustParseAddrPort("[::ffff:127.0.0.1]:41668")
	uid, ok := socketUID([]byte(tcp6), unmapped(mapped), netip.MustParseAddrPort("127.0.0.1:5173"))
	if !ok || uid != 997 {
		t.Errorf("mapped: got %d %v", uid, ok)
	}
	uid, ok = socketUID([]byte(tcp6), netip.MustParseAddrPort("[::1]:41669"), netip.MustParseAddrPort("[::1]:5173"))
	if !ok || uid != 996 {
		t.Errorf("::1: got %d %v", uid, ok)
	}
}

func TestMalformedProcNetRowsAreSkipped(t *testing.T) {
	table := "header\n\n garbage\n   0: 0100007F:A2C2 0100007F:1435 01 x\n   1: zzzz:A2C2 0100007F:1435 01 0:0 0:0 0 1000 0 1\n   2: 0100007F:A2C2 0100007F:1435 01 0:0 0:0 0 notauid 0 1\n"
	if uid, ok := socketUID([]byte(table), netip.MustParseAddrPort("127.0.0.1:41666"), netip.MustParseAddrPort("127.0.0.1:5173")); ok {
		t.Errorf("found uid %d", uid)
	}
}

func TestOnlyAConnListedUnderThisUsersUIDPasses(t *testing.T) {
	needLittleEndian(t)
	tables := map[string][]byte{"/proc/net/tcp": []byte(tcp), "/proc/net/tcp6": []byte(tcp6)}
	read := func(f string) ([]byte, error) {
		if b, ok := tables[f]; ok {
			return b, nil
		}
		return nil, os.ErrNotExist
	}
	conn := func(client string) net.Conn {
		return addrConn{remote: net.TCPAddrFromAddrPort(netip.MustParseAddrPort(client)), local: net.TCPAddrFromAddrPort(netip.MustParseAddrPort("127.0.0.1:5173"))}
	}
	for client, want := range map[string]bool{
		"127.0.0.1:41666":          true,
		"127.0.0.1:41667":          false,
		"[::ffff:127.0.0.1]:41668": false,
		"127.0.0.1:41999":          false,
	} {
		if got := ownedBy(conn(client), 1000, read); got != want {
			t.Errorf("%s as uid 1000: got %v, want %v", client, got, want)
		}
	}
	if ownedBy(conn("127.0.0.1:41666"), 1000, func(string) ([]byte, error) { return nil, os.ErrNotExist }) {
		t.Error("a conn was allowed with no /proc/net/tcp to read")
	}
}

type addrConn struct {
	net.Conn
	remote, local net.Addr
}

func (c addrConn) RemoteAddr() net.Addr { return c.remote }
func (c addrConn) LocalAddr() net.Addr  { return c.local }
