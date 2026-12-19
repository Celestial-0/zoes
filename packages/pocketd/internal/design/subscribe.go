package design

// maxQueued is how many events a slow subscriber may fall behind by before they collapse into one.
const maxQueued = 64

type subscriber struct {
	queue []Event
	wake  chan struct{}
	out   chan Event
	done  chan struct{}
}

// Subscribe delivers every change the store announces, in order, until cancel is called. A subscriber that falls
// far behind gets one event with no DesignID in place of the ones it missed.
func (s *Store) Subscribe() (<-chan Event, func()) {
	sub := &subscriber{wake: make(chan struct{}, 1), out: make(chan Event), done: make(chan struct{})}
	s.mu.Lock()
	s.subs[sub] = struct{}{}
	s.mu.Unlock()
	go func() {
		for {
			s.mu.Lock()
			var next Event
			ok := len(sub.queue) > 0
			if ok {
				next, sub.queue = sub.queue[0], sub.queue[1:]
			}
			s.mu.Unlock()
			if !ok {
				select {
				case <-sub.wake:
					continue
				case <-sub.done:
					return
				}
			}
			select {
			case sub.out <- next:
			case <-sub.done:
				return
			}
		}
	}()
	return sub.out, func() {
		s.mu.Lock()
		if _, ok := s.subs[sub]; ok {
			delete(s.subs, sub)
			close(sub.done)
		}
		s.mu.Unlock()
	}
}

func (s *Store) publish(ev Event) {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.seen = max(s.seen, ev.CatalogVersion)
	for sub := range s.subs {
		if len(sub.queue) >= maxQueued {
			sub.queue = []Event{{CatalogVersion: ev.CatalogVersion}}
		} else {
			sub.queue = append(sub.queue, ev)
		}
		select {
		case sub.wake <- struct{}{}:
		default:
		}
	}
}
