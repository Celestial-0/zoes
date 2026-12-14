package preview

/*
#include <stdlib.h>
#include <stdint.h>
#include <libproc.h>
#include <sys/proc_info.h>
#include <arpa/inet.h>

static int holds(int pid, uint32_t laddr, int lport, uint32_t raddr, int rport) {
	int size = proc_pidinfo(pid, PROC_PIDLISTFDS, 0, NULL, 0);
	if (size <= 0) return 0;
	struct proc_fdinfo *fds = malloc(size);
	if (!fds) return 0;
	size = proc_pidinfo(pid, PROC_PIDLISTFDS, 0, fds, size);
	int found = 0;
	for (int i = 0; i < size / (int)PROC_PIDLISTFD_SIZE && !found; i++) {
		if (fds[i].proc_fdtype != PROX_FDTYPE_SOCKET) continue;
		struct socket_fdinfo si;
		if (proc_pidfdinfo(pid, fds[i].proc_fd, PROC_PIDFDSOCKETINFO, &si, sizeof si) < (int)sizeof si) continue;
		if (si.psi.soi_kind != SOCKINFO_TCP) continue;
		struct in_sockinfo *in = &si.psi.soi_proto.pri_tcp.tcpsi_ini;
		// An IPv4-mapped peer's socket keeps its IPv4 address in the same place.
		found = ntohs((uint16_t)in->insi_lport) == lport && ntohs((uint16_t)in->insi_fport) == rport &&
			in->insi_laddr.ina_46.i46a_addr4.s_addr == laddr && in->insi_faddr.ina_46.i46a_addr4.s_addr == raddr;
	}
	free(fds);
	return found;
}

// user_holds is whether a process of uid has the IPv4 TCP socket laddr:lport connected to raddr:rport.
static int user_holds(int uid, uint32_t laddr, int lport, uint32_t raddr, int rport) {
	int size = proc_listpids(PROC_UID_ONLY, uid, NULL, 0);
	if (size <= 0) return 0;
	int *pids = malloc(size);
	if (!pids) return 0;
	size = proc_listpids(PROC_UID_ONLY, uid, pids, size);
	int found = 0;
	for (int i = 0; i < size / (int)sizeof(int) && !found; i++) found = holds(pids[i], laddr, lport, raddr, rport);
	free(pids);
	return found;
}
*/
import "C"

import (
	"encoding/binary"
	"net"
	"os"
)

// sameUser is whether a process of this user holds the other end of c.
func sameUser(c net.Conn) bool { return heldBy(c, os.Getuid()) }

func heldBy(c net.Conn, uid int) bool {
	remote, ok := c.RemoteAddr().(*net.TCPAddr)
	local, lok := c.LocalAddr().(*net.TCPAddr)
	if !ok || !lok || remote.IP.To4() == nil || local.IP.To4() == nil {
		return false
	}
	addr := func(a *net.TCPAddr) C.uint32_t { return C.uint32_t(binary.NativeEndian.Uint32(a.IP.To4())) }
	return C.user_holds(C.int(uid), addr(remote), C.int(remote.Port), addr(local), C.int(local.Port)) != 0
}
