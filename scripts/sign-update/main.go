// Command sign-update writes the manifest the Linux and Windows apps poll for updates (crates/updater): the release's
// version, its file's URL and SHA-256, and an Ed25519 signature over "zoes-update <target> <version> <sha256>", made
// with the key Sparkle signs the macOS releases with.
//
// Usage: ANYWHERE_SPARKLE_KEY=<base64 seed> go run . <target> <version> <url> <base64 public key> < file > manifest.json
package main

import (
	"bytes"
	"crypto/ed25519"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"strings"
)

type manifest struct {
	Version   string `json:"version"`
	URL       string `json:"url"`
	SHA256    string `json:"sha256"`
	Signature string `json:"signature"`
}

func main() {
	if len(os.Args) != 5 {
		fmt.Fprintln(os.Stderr, "usage: ANYWHERE_SPARKLE_KEY=<base64 seed> sign-update <target> <version> <url> <base64 public key> < file")
		os.Exit(2)
	}
	out, err := sign(os.Args[1], os.Args[2], os.Args[3], os.Args[4], os.Getenv("ANYWHERE_SPARKLE_KEY"), os.Stdin)
	if err != nil {
		fmt.Fprintln(os.Stderr, "sign-update:", err)
		os.Exit(1)
	}
	if _, err := os.Stdout.Write(out); err != nil {
		fmt.Fprintln(os.Stderr, "sign-update:", err)
		os.Exit(1)
	}
}

func sign(target, version, url, public, secret string, file io.Reader) ([]byte, error) {
	seed, err := base64.StdEncoding.DecodeString(strings.Join(strings.Fields(secret), ""))
	if err != nil {
		return nil, fmt.Errorf("the key isn't base64: %w", err)
	}
	if len(seed) != ed25519.SeedSize {
		return nil, fmt.Errorf("the key is %d bytes; want a %d-byte Ed25519 seed", len(seed), ed25519.SeedSize)
	}
	key := ed25519.NewKeyFromSeed(seed)
	want, err := base64.StdEncoding.DecodeString(public)
	if err != nil || !bytes.Equal(key.Public().(ed25519.PublicKey), want) {
		return nil, errors.New("the key isn't the one the app checks updates with")
	}
	h := sha256.New()
	if _, err := io.Copy(h, file); err != nil {
		return nil, err
	}
	sum := hex.EncodeToString(h.Sum(nil))
	signature := ed25519.Sign(key, fmt.Appendf(nil, "zoes-update %s %s %s", target, version, sum))
	out, err := json.MarshalIndent(manifest{version, url, sum, base64.StdEncoding.EncodeToString(signature)}, "", "  ")
	return append(out, '\n'), err
}
