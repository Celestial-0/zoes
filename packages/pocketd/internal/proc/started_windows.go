package proc

// Started is when pid started, in unix milliseconds. With the pid it names one process: a reused pid starts later.
func Started(pid int) (int64, error) {
	ns, err := created(pid)
	return ns / 1e6, err
}

// Tree is pid and every process under it.
func Tree(pid int) ([]int, error) { return Members(pid) }
