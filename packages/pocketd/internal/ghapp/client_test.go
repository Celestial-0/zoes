package ghapp

import (
	"context"
	"crypto"
	"crypto/rand"
	"crypto/rsa"
	"crypto/sha256"
	"crypto/x509"
	"encoding/base64"
	"encoding/json"
	"encoding/pem"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"slices"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

var testKey = sync.OnceValue(func() *rsa.PrivateKey {
	k, err := rsa.GenerateKey(rand.Reader, 2048)
	if err != nil {
		panic(err)
	}
	return k
})

// fakeGitHub answers as GitHub for an App installed on "o/r" as installation 42, whose bot is "crew[bot]".
// Each mint's token is numbered and runs for an hour from now(); bodies holds each mint's request body.
type fakeGitHub struct {
	now   func() time.Time
	mints atomic.Int32

	mu     sync.Mutex
	bodies []string
}

func (f *fakeGitHub) mintBodies() []string {
	f.mu.Lock()
	defer f.mu.Unlock()
	return slices.Clone(f.bodies)
}

func (f *fakeGitHub) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	jwtAuth := func() bool {
		tok, ok := strings.CutPrefix(r.Header.Get("Authorization"), "Bearer ")
		if !ok || verify(tok, &testKey().PublicKey) != nil {
			http.Error(w, "bad JWT", http.StatusUnauthorized)
			return false
		}
		return true
	}
	switch {
	case r.Method == http.MethodGet && r.URL.Path == "/repos/o/r/installation":
		if jwtAuth() {
			fmt.Fprint(w, `{"id":42}`)
		}
	case r.Method == http.MethodGet && strings.HasPrefix(r.URL.Path, "/repos/"):
		http.Error(w, `{"message":"Not Found"}`, http.StatusNotFound)
	case r.Method == http.MethodPost && r.URL.Path == "/app/installations/42/access_tokens":
		if jwtAuth() {
			body, _ := io.ReadAll(r.Body)
			f.mu.Lock()
			f.bodies = append(f.bodies, string(body))
			f.mu.Unlock()
			n := f.mints.Add(1)
			json.NewEncoder(w).Encode(map[string]any{"token": fmt.Sprintf("ghs_%d", n), "expires_at": f.now().Add(time.Hour).UTC().Format(time.RFC3339)})
		}
	case r.Method == http.MethodGet && r.URL.Path == "/app":
		if jwtAuth() {
			fmt.Fprint(w, `{"slug":"crew"}`)
		}
	case r.Method == http.MethodGet && r.URL.Path == "/users/crew[bot]":
		fmt.Fprint(w, `{"id":7}`)
	default:
		http.Error(w, "unexpected "+r.Method+" "+r.URL.Path, http.StatusTeapot)
	}
}

// verify checks token's RS256 signature with pub.
func verify(token string, pub *rsa.PublicKey) error {
	parts := strings.Split(token, ".")
	if len(parts) != 3 {
		return errors.New("not three parts")
	}
	sig, err := base64.RawURLEncoding.DecodeString(parts[2])
	if err != nil {
		return err
	}
	sum := sha256.Sum256([]byte(parts[0] + "." + parts[1]))
	return rsa.VerifyPKCS1v15(pub, crypto.SHA256, sum[:], sig)
}

type clock struct{ at atomic.Int64 }

func (c *clock) now() time.Time         { return time.Unix(c.at.Load(), 0) }
func (c *clock) pass(d time.Duration)   { c.at.Add(int64(d / time.Second)) }
func newClock() *clock                  { c := &clock{}; c.at.Store(1_800_000_000); return c }
func keyFunc() (*rsa.PrivateKey, error) { return testKey(), nil }

func serve(t *testing.T, c *clock) (*fakeGitHub, string) {
	f := &fakeGitHub{now: c.now}
	srv := httptest.NewServer(f)
	t.Cleanup(srv.Close)
	return f, srv.URL
}

func TestJWTIsRS256SignedByTheKeyAndNamesTheApp(t *testing.T) {
	now := time.Unix(1_800_000_000, 0)
	tok, err := JWT(testKey(), "123", now)
	if err != nil {
		t.Fatal(err)
	}
	if err := verify(tok, &testKey().PublicKey); err != nil {
		t.Fatalf("signature: %v", err)
	}
	parts := strings.Split(tok, ".")
	var header struct{ Alg, Typ string }
	var claims struct {
		IAT int64  `json:"iat"`
		EXP int64  `json:"exp"`
		ISS string `json:"iss"`
	}
	for i, v := range []any{&header, &claims} {
		raw, err := base64.RawURLEncoding.DecodeString(parts[i])
		if err != nil {
			t.Fatal(err)
		}
		if err := json.Unmarshal(raw, v); err != nil {
			t.Fatal(err)
		}
	}
	if header.Alg != "RS256" || header.Typ != "JWT" {
		t.Errorf("header = %+v", header)
	}
	if claims.ISS != "123" || claims.IAT != now.Unix()-60 || claims.EXP != now.Unix()+540 {
		t.Errorf("claims = %+v", claims)
	}
	other, _ := rsa.GenerateKey(rand.Reader, 2048)
	if verify(tok, &other.PublicKey) == nil {
		t.Error("another key verified the JWT")
	}
}

func TestParseKeyReadsPKCS1AndPKCS8PEM(t *testing.T) {
	pkcs8, _ := x509.MarshalPKCS8PrivateKey(testKey())
	for name, block := range map[string]*pem.Block{
		"pkcs1": {Type: "RSA PRIVATE KEY", Bytes: x509.MarshalPKCS1PrivateKey(testKey())},
		"pkcs8": {Type: "PRIVATE KEY", Bytes: pkcs8},
	} {
		k, err := ParseKey(pem.EncodeToMemory(block))
		if err != nil || !k.Equal(testKey()) {
			t.Errorf("%s: %v", name, err)
		}
	}
	if _, err := ParseKey([]byte("not a key")); err == nil {
		t.Error("parsed a file that isn't PEM")
	}
}

func TestInstallationIsLookedUpWithTheJWTAndMintsItsToken(t *testing.T) {
	c := newClock()
	f, api := serve(t, c)
	cl := &Client{API: api, AppID: "123", Key: keyFunc, Now: c.now}
	inst, err := cl.Installation(context.Background(), "o/r")
	if err != nil || inst != 42 {
		t.Fatalf("Installation = %d, %v", inst, err)
	}
	tok, err := cl.Token(context.Background(), inst)
	if err != nil || tok.Value != "ghs_1" || !tok.Expires.Equal(c.now().Add(time.Hour)) {
		t.Fatalf("Token = %+v, %v", tok, err)
	}
	if f.mints.Load() != 1 {
		t.Errorf("mints = %d", f.mints.Load())
	}
	if _, err := cl.Installation(context.Background(), "o/elsewhere"); !errors.Is(err, ErrNotInstalled) {
		t.Errorf("a repo the App isn't on: %v", err)
	}
}

func TestATokenIsCachedUntilFiveMinutesBeforeItExpires(t *testing.T) {
	c := newClock()
	f, api := serve(t, c)
	cl := &Client{API: api, AppID: "123", Key: keyFunc, Now: c.now}
	ctx := context.Background()
	if tok, _ := cl.Token(ctx, 42); tok.Value != "ghs_1" {
		t.Fatalf("first token = %q", tok.Value)
	}
	c.pass(54 * time.Minute)
	if tok, _ := cl.Token(ctx, 42); tok.Value != "ghs_1" {
		t.Errorf("at 54 minutes = %q, want the cached ghs_1", tok.Value)
	}
	c.pass(time.Minute + time.Second)
	if tok, _ := cl.Token(ctx, 42); tok.Value != "ghs_2" {
		t.Errorf("past 55 minutes = %q, want a new ghs_2", tok.Value)
	}
	if f.mints.Load() != 2 {
		t.Errorf("mints = %d, want 2", f.mints.Load())
	}
}

func TestTheBotIsTheAppsSlugAndItsUserID(t *testing.T) {
	c := newClock()
	_, api := serve(t, c)
	cl := &Client{API: api, AppID: "123", Key: keyFunc, Now: c.now}
	b, err := cl.Bot(context.Background())
	if err != nil {
		t.Fatal(err)
	}
	if b.Login() != "crew[bot]" || b.Email() != "7+crew[bot]@users.noreply.github.com" {
		t.Errorf("bot = %s <%s>", b.Login(), b.Email())
	}
}

func TestARepoTokenIsNarrowedToThatRepoAndCachedPerRepo(t *testing.T) {
	c := newClock()
	f, api := serve(t, c)
	cl := &Client{API: api, AppID: "123", Key: keyFunc, Now: c.now}
	ctx := context.Background()
	tok, err := cl.RepoToken(ctx, 42, "o/r")
	if err != nil || tok.Value != "ghs_1" {
		t.Fatalf("RepoToken(o/r) = %+v, %v", tok, err)
	}
	if again, err := cl.RepoToken(ctx, 42, "o/r"); err != nil || again.Value != "ghs_1" {
		t.Errorf("a second RepoToken(o/r) = %+v, %v; want the cached ghs_1", again, err)
	}
	other, err := cl.RepoToken(ctx, 42, "o/other")
	if err != nil || other.Value != "ghs_2" {
		t.Errorf("RepoToken(o/other) = %+v, %v; want a token of its own", other, err)
	}
	wide, err := cl.Token(ctx, 42)
	if err != nil || wide.Value != "ghs_3" {
		t.Errorf("Token(42) = %+v, %v; want the installation-wide token minted apart", wide, err)
	}
	want := []string{`{"repositories":["r"]}`, `{"repositories":["other"]}`, ``}
	if got := f.mintBodies(); !slices.Equal(got, want) {
		t.Errorf("mint bodies = %q, want %q", got, want)
	}
	c.pass(56 * time.Minute)
	if fresh, err := cl.RepoToken(ctx, 42, "o/r"); err != nil || fresh.Value != "ghs_4" {
		t.Errorf("RepoToken(o/r) four minutes before expiry = %+v, %v; want a new mint", fresh, err)
	}
}
