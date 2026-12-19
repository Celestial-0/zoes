package voice

import "golang.org/x/sys/windows"

// useUTF8 makes the pseudoconsole read what the fake prints as UTF-8, not the OEM code page.
func useUTF8() { windows.SetConsoleOutputCP(65001) }
