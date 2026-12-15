package providers

var Kimi = Spec{
	ID:        "kimi",
	Name:      "Kimi Code CLI",
	Transport: ACP,
	Efforts:   []string{},
	Plan:      true,
	Chat:      Chat{Interrupt: true, SendWhileWorking: true},
	Flags:     Flags{Model: "-m", Full: "--auto"},
	Args:      [3]string{"", "-S", ""},
	SignIn:    []string{"login"},
	NotAgent: []string{"export", "fork", "provider", "session", "acp", "web", "rc", "remote", "login", "doctor", "vis", "install-desktop", "app", "migrate",
		"import-sessions", "upgrade", "update", "-p", "--prompt", "-h", "--help", "-V", "--version"},
}
