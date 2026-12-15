package providers

var Copilot = Spec{
	ID:        "copilot",
	Name:      "GitHub Copilot CLI",
	Transport: ACP,
	Efforts:   []string{},
	Plan:      true,
	Chat:      Chat{Interrupt: true, SendWhileWorking: true},
	Flags:     Flags{Model: "--model", Full: "--allow-all", Plan: [2]string{"--mode", "plan"}},
	Args:      [3]string{"-i", "--resume", ""},
	SignIn:    []string{"login"},
	NotAgent: []string{"--acp", "app", "login", "help", "init", "config", "update", "version", "workflow", "sessions", "memories", "plugin", "mcp", "skill",
		"instruction", "lsp", "sandbox", "completion", "-p", "--prompt", "-h", "--help", "-v", "--version"},
}
