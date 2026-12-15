package bots

import (
	"slices"
	"testing"
)

func TestOnlyFilesInNoneOfABotsFoldersAreOutside(t *testing.T) {
	for _, c := range []struct {
		name          string
		folders, want []string
	}{
		{"anywhere", nil, nil},
		{"a folder and all under it", []string{"apps/web/**"}, []string{"README.md", "apps/website/x.ts", "apps/api/main.go"}},
		{"a folder with no stars", []string{"apps/web"}, []string{"README.md", "apps/website/x.ts", "apps/api/main.go"}},
		{"two folders", []string{"apps/web/**", "apps/api"}, []string{"README.md", "apps/website/x.ts"}},
		{"one star is one folder", []string{"apps/*/src"}, []string{"README.md", "apps/website/x.ts", "apps/api/main.go"}},
		{"files by their ending", []string{"**/*.ts"}, []string{"README.md", "apps/api/main.go"}},
		{"the whole project", []string{"."}, nil},
	} {
		files := []string{"README.md", "apps/web/src/a.ts", "apps/website/x.ts", "apps/api/main.go"}
		if got := Outside(c.folders, files); !slices.Equal(got, c.want) {
			t.Errorf("%s: %q, want %q", c.name, got, c.want)
		}
	}
}
