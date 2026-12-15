package providers

var Vibe = Spec{
	ID:         "vibe",
	Name:       "Mistral Vibe",
	ACPCommand: "vibe-acp",
	Transport:  ACP,
	Efforts:    []string{},
	Plan:       true,
	Chat:       Chat{Interrupt: true, SendWhileWorking: true},
	Flags:      Flags{Model: "--model"},
	Args:       [3]string{"", "--resume", ""},
	SignIn:     []string{"--setup"},
	NotAgent:   []string{"mcp", "config", "logout", "help", "--setup", "-p", "--prompt", "-h", "--help", "-v", "--version"},
}
