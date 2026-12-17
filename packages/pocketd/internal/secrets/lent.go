package secrets

import (
	"maps"
	"strings"
	"sync"
)

// Lent is Base with secrets another computer lends for the runs of its bots here, held in memory only: they are never
// written to Base, a file or a log, and go when pocketd stops. Base may be nil.
type Lent struct {
	Base Store

	mu    sync.Mutex
	items map[string]string
}

// Lend replaces every lent item under prefix with items, which must all be under it.
func (l *Lent) Lend(prefix string, items map[string]string) {
	l.mu.Lock()
	defer l.mu.Unlock()
	if l.items == nil {
		l.items = map[string]string{}
	}
	maps.DeleteFunc(l.items, func(k, _ string) bool { return strings.HasPrefix(k, prefix) })
	for k, v := range items {
		if strings.HasPrefix(k, prefix) {
			l.items[k] = v
		}
	}
}

func (l *Lent) Get(item string) (string, error) {
	l.mu.Lock()
	v, ok := l.items[item]
	l.mu.Unlock()
	if ok {
		return v, nil
	}
	if l.Base == nil {
		return "", ErrNotFound
	}
	return l.Base.Get(item)
}

func (l *Lent) Set(item, value string) error {
	if l.Base == nil {
		return ErrNotFound
	}
	return l.Base.Set(item, value)
}

func (l *Lent) Delete(item string) error {
	if l.Base == nil {
		return nil
	}
	return l.Base.Delete(item)
}

func (l *Lent) Encrypted() bool { return l.Base != nil && l.Base.Encrypted() }
