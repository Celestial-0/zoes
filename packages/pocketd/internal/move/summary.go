package move

import (
	"fmt"
	"strings"
)

type Known struct {
	Title, Branch  string
	Files          int
	Asked, Replied string
}

func Draft(k Known) string {
	if k.Asked == "" {
		return ""
	}
	out := fmt.Sprintf("We're continuing “%s” on branch %s", k.Title, k.Branch)
	switch k.Files {
	case 0:
		out += "."
	case 1:
		out += ", with 1 changed file."
	default:
		out += fmt.Sprintf(", with %d changed files.", k.Files)
	}
	out += "\n\nLast request:\n" + strings.TrimSpace(k.Asked)
	r := []rune(strings.TrimSpace(k.Replied))
	if len(r) > 0 {
		more := ""
		if len(r) > 1200 {
			r = r[:1200]
			more = "…"
		}
		out += "\n\nWhere it got to:\n" + string(r) + more
	}
	return out + "\n\nPick up from here."
}
