package voice

import (
	"fmt"
	"os"
	"os/exec"
	"strconv"
	"strings"
	"time"

	"golang.org/x/term"
)

// The tests run this binary as claude: Find points at it and the env says how to behave. It draws what the
// CLI draws, with \r\n between lines, and runs $VISUAL the way Claude Code does.
//
//	ZOES_FAKE_CLAUDE      boot, nospeech, nomic, crash (exits on Space) or login (a screen that is never ready)
//	ZOES_FAKE_TRANSCRIPT  what each dictation hears, one per "|"
//	ZOES_FAKE_AUTH        what `auth status` prints
//	ZOES_FAKE_BEAT        a file the fake rewrites every 20 ms for as long as it lives
//	ZOES_FAKE_WORD_MS     how often it hears another word while listening; 20 by default
const fakeVar = "ZOES_FAKE_CLAUDE"

func fakeClaude() {
	if len(os.Args) > 2 && os.Args[1] == "auth" && os.Args[2] == "status" {
		fmt.Print(os.Getenv("ZOES_FAKE_AUTH"))
		return
	}
	useUTF8()
	if _, err := term.MakeRaw(int(os.Stdin.Fd())); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(2)
	}
	if beat := os.Getenv("ZOES_FAKE_BEAT"); beat != "" {
		go func() {
			for n := 0; ; n++ {
				os.WriteFile(beat, []byte(strconv.Itoa(n)), 0o600)
				time.Sleep(20 * time.Millisecond)
			}
		}()
	}
	mode := os.Getenv(fakeVar)
	transcripts := strings.Split(os.Getenv("ZOES_FAKE_TRANSCRIPT"), "|")
	input := ""
	show := func(lines ...string) { fmt.Print("\x1b[2J\x1b[H" + strings.Join(lines, "\r\n")) }
	// The hint line rotates; the real one often leaves out "hold space to speak".
	status := "  ⏸ manual mode on · ? for shortcuts"
	home := func() { show("❯ "+input, status) }

	keys := make(chan byte)
	go func() {
		b := make([]byte, 1)
		for {
			if n, err := os.Stdin.Read(b); err != nil {
				os.Exit(0)
			} else if n == 1 {
				keys <- b[0]
			}
		}
	}()
	if mode == "login" {
		show("Welcome to Claude Code", "Please run /login")
		select {}
	}
	home()
	release := 300 * time.Millisecond
	if ms, err := strconv.Atoi(os.Getenv("ZOES_FAKE_RELEASE_MS")); err == nil {
		release = time.Duration(ms) * time.Millisecond
	}
	var lastSpace time.Time
	listening, dictations := false, 0
	said := 0
	listen := func() {
		words := strings.Fields(transcripts[min(dictations, len(transcripts)-1)])
		show("❯ "+strings.Join(words[:min(said, len(words))], " ")+"▃", strings.Repeat("─", 40), status+"      listening…")
	}
	word := 20 * time.Millisecond
	if ms, err := strconv.Atoi(os.Getenv("ZOES_FAKE_WORD_MS")); err == nil {
		word = time.Duration(ms) * time.Millisecond
	}
	beat := time.NewTicker(word)
	check := time.NewTicker(20 * time.Millisecond)
	for {
		select {
		case <-beat.C:
			if listening && mode != "nomic" {
				said++
				listen()
			}
		case k := <-keys:
			switch k {
			case ' ':
				lastSpace = time.Now()
				if !listening {
					if mode == "crash" {
						os.Exit(1)
					}
					listening, said = true, 0
					if mode == "nomic" {
						show("❯ ", status+"      No audio detected from microphone. Check your input device.")
						continue
					}
					listen()
				}
			case 0x07:
				input = grab(input)
				home()
			}
		case <-check.C:
			if listening && mode != "nomic" && time.Since(lastSpace) > release {
				listening = false
				show("Transcribing…")
				time.Sleep(100 * time.Millisecond)
				if mode == "nospeech" {
					show("❯ ", status+"      No speech detected")
					continue
				}
				input = transcripts[min(dictations, len(transcripts)-1)]
				dictations++
				home()
			}
		}
	}
}

// grab is what Ctrl+G does: the input goes to $VISUAL in a file, and what the file holds after is the input.
func grab(input string) string {
	f, err := os.CreateTemp("", "fake-claude-*.txt")
	if err != nil {
		return input
	}
	defer os.Remove(f.Name())
	f.WriteString(input)
	f.Close()
	if err := exec.Command(os.Getenv("VISUAL"), f.Name()).Run(); err != nil {
		return input
	}
	b, _ := os.ReadFile(f.Name())
	return string(b)
}
