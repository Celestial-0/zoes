package main

import (
	"crypto/ed25519"
	"encoding/base64"
	"encoding/json"
	"strings"
	"testing"
)

func keys(t *testing.T) (secret, public string) {
	pub, priv, err := ed25519.GenerateKey(nil)
	if err != nil {
		t.Fatal(err)
	}
	return base64.StdEncoding.EncodeToString(priv.Seed()), base64.StdEncoding.EncodeToString(pub)
}

func TestTheManifestIsSignedOverTargetVersionAndDigest(t *testing.T) {
	secret, public := keys(t)
	out, err := sign("linux-amd64", "0.2.0", "https://dl.zoes.dev/v0.2.0/Zoes-linux-amd64.tar.gz", public, secret[:20]+"\n"+secret[20:], strings.NewReader("hello"))
	if err != nil {
		t.Fatal(err)
	}
	var m manifest
	if err := json.Unmarshal(out, &m); err != nil {
		t.Fatal(err)
	}
	if m.SHA256 != "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824" || m.Version != "0.2.0" {
		t.Fatalf("manifest %+v", m)
	}
	pub, _ := base64.StdEncoding.DecodeString(public)
	sig, _ := base64.StdEncoding.DecodeString(m.Signature)
	if !ed25519.Verify(pub, []byte("zoes-update linux-amd64 0.2.0 "+m.SHA256), sig) {
		t.Fatal("signature doesn't verify")
	}
	if ed25519.Verify(pub, []byte("zoes-update windows-amd64 0.2.0 "+m.SHA256), sig) {
		t.Fatal("signature verifies for another target")
	}
}

// The Rust side checks the same signature (crates/updater: a_manifest_the_go_signer_made_verifies).
func TestTheSignatureIsTheOneTheAppChecks(t *testing.T) {
	seed := make([]byte, ed25519.SeedSize)
	for i := range seed {
		seed[i] = byte(i + 1)
	}
	out, err := sign("linux-amd64", "0.2.0", "u", "ebVWLo/mVPlAeLES6KmLp5AfhTrmlb7X4OORC60ElmQ=", base64.StdEncoding.EncodeToString(seed), strings.NewReader("hello"))
	if err != nil {
		t.Fatal(err)
	}
	var m manifest
	if err := json.Unmarshal(out, &m); err != nil {
		t.Fatal(err)
	}
	if m.Signature != "dOudK3QYFLdqoTWyKiYAUFNV+wjvyYWz1A0BU05RrmVTAdA21e05eWZoetBfKKZYXyJNMQyFkvMqHMkD5E0WDg==" {
		t.Fatalf("signature %s", m.Signature)
	}
}

func TestAKeyThatIsntASeedForThePublicKeyIsRefused(t *testing.T) {
	secret, public := keys(t)
	_, other := keys(t)
	if _, err := sign("linux-amd64", "0.2.0", "u", other, secret, strings.NewReader("")); err == nil {
		t.Fatal("signed with a key the app doesn't check with")
	}
	legacy := base64.StdEncoding.EncodeToString(make([]byte, 96))
	if _, err := sign("linux-amd64", "0.2.0", "u", public, legacy, strings.NewReader("")); err == nil || !strings.Contains(err.Error(), "96 bytes") {
		t.Fatalf("legacy key: %v", err)
	}
	if _, err := sign("linux-amd64", "0.2.0", "u", public, "", strings.NewReader("")); err == nil {
		t.Fatal("signed with no key")
	}
}
