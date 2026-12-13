package hostop

import (
	"context"
	"fmt"
	"net/url"
	"strings"
	"time"
)

func Origin(ctx context.Context, env []string, dir string) (string, error) {
	code, out, stderr, err := Run(ctx, env, dir, []string{"git", "remote", "get-url", "origin"}, nil, 10*time.Second)
	if err != nil {
		return "", err
	}
	if code != 0 {
		return "", fmt.Errorf("%s", strings.TrimSpace(string(stderr)))
	}
	return publicOrigin(strings.TrimSpace(string(out))), nil
}
func publicOrigin(origin string) string {
	if strings.Contains(origin, "://") {
		if u, err := url.Parse(origin); err == nil {
			if u.User != nil {
				if u.Scheme == "ssh" {
					u.User = url.User(u.User.Username())
				} else {
					u.User = nil
				}
			}
			u.RawQuery, u.Fragment = "", ""
			return u.String()
		}
	}
	return origin
}
