// Package ghapp gives Bot sessions a GitHub identity of their own: a GitHub App the user creates, whose
// installation tokens git and gh use instead of the user's login. A ruleset on main that the App cannot
// bypass then keeps every Bot from merging or pushing there; the user approves and merges.
package ghapp

import (
	"bytes"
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
	"strconv"
	"strings"
	"sync"
	"time"
)

// DefaultAPI is github.com's REST API.
const DefaultAPI = "https://api.github.com"

// refreshBefore is how long before it expires a cached installation token is replaced.
const refreshBefore = 5 * time.Minute

// ErrNotInstalled is a repository the App is not installed on.
var ErrNotInstalled = errors.New("the GitHub App isn't installed on this repository")

// Token is an installation access token and when GitHub stops taking it.
type Token struct {
	Value   string
	Expires time.Time
}

// fresh is whether t still has more than refreshBefore to run at now.
func (t Token) fresh(now time.Time) bool {
	return t.Value != "" && now.Add(refreshBefore).Before(t.Expires)
}

// Bot is the App's bot user, whom commits are made as.
type Bot struct {
	Slug string
	ID   int64
}

// Login is the bot user's GitHub login.
func (b Bot) Login() string { return b.Slug + "[bot]" }

// Email is the bot user's noreply address, which GitHub links to the bot user.
func (b Bot) Email() string {
	return strconv.FormatInt(b.ID, 10) + "+" + b.Login() + "@users.noreply.github.com"
}

// Client calls GitHub's API as one App. It caches each repository's installation, each installation's
// token until refreshBefore its expiry, and the bot user.
type Client struct {
	API   string
	AppID string
	Key   func() (*rsa.PrivateKey, error)
	HTTP  *http.Client
	Now   func() time.Time

	mu     sync.Mutex
	repos  map[string]int64
	tokens map[int64]Token
	// repoTokens are tokens narrowed to one repository, by "owner/name".
	repoTokens map[string]Token
	bot        Bot
}

func (c *Client) now() time.Time {
	if c.Now != nil {
		return c.Now()
	}
	return time.Now()
}

// JWT is the App's RS256 token for appID at now. GitHub allows ten minutes; it starts a minute early for
// a clock that runs ahead of GitHub's.
func JWT(key *rsa.PrivateKey, appID string, now time.Time) (string, error) {
	enc := base64.RawURLEncoding
	header := enc.EncodeToString([]byte(`{"alg":"RS256","typ":"JWT"}`))
	claims, err := json.Marshal(struct {
		IAT int64  `json:"iat"`
		EXP int64  `json:"exp"`
		ISS string `json:"iss"`
	}{now.Add(-time.Minute).Unix(), now.Add(9 * time.Minute).Unix(), appID})
	if err != nil {
		return "", err
	}
	signed := header + "." + enc.EncodeToString(claims)
	sum := sha256.Sum256([]byte(signed))
	sig, err := rsa.SignPKCS1v15(rand.Reader, key, crypto.SHA256, sum[:])
	if err != nil {
		return "", err
	}
	return signed + "." + enc.EncodeToString(sig), nil
}

// ParseKey reads the private key GitHub gives an App: PEM, PKCS#1 or PKCS#8.
func ParseKey(data []byte) (*rsa.PrivateKey, error) {
	block, _ := pem.Decode(data)
	if block == nil {
		return nil, errors.New("the key isn't a PEM file")
	}
	if k, err := x509.ParsePKCS1PrivateKey(block.Bytes); err == nil {
		return k, nil
	}
	k, err := x509.ParsePKCS8PrivateKey(block.Bytes)
	if err != nil {
		return nil, errors.New("the key isn't an RSA private key")
	}
	rsaKey, ok := k.(*rsa.PrivateKey)
	if !ok {
		return nil, errors.New("the key isn't an RSA private key")
	}
	return rsaKey, nil
}

// Installation is the App's installation on repo ("owner/name"), or ErrNotInstalled.
func (c *Client) Installation(ctx context.Context, repo string) (int64, error) {
	c.mu.Lock()
	id, ok := c.repos[repo]
	c.mu.Unlock()
	if ok {
		return id, nil
	}
	var out struct {
		ID int64 `json:"id"`
	}
	auth, err := c.jwt()
	if err != nil {
		return 0, err
	}
	if err := c.do(ctx, http.MethodGet, "/repos/"+repo+"/installation", auth, nil, &out); err != nil {
		return 0, err
	}
	c.mu.Lock()
	if c.repos == nil {
		c.repos = map[string]int64{}
	}
	c.repos[repo] = out.ID
	c.mu.Unlock()
	return out.ID, nil
}

// Token is installation's access token: the cached one while it is fresh, else a new one. It reaches every
// repository the App is installed on, so only the gh config folders of 0.1.81 bot terminals still use it.
func (c *Client) Token(ctx context.Context, installation int64) (Token, error) {
	c.mu.Lock()
	t := c.tokens[installation]
	c.mu.Unlock()
	if t.fresh(c.now()) {
		return t, nil
	}
	t, err := c.mint(ctx, installation, nil)
	if err != nil {
		return Token{}, err
	}
	c.mu.Lock()
	if c.tokens == nil {
		c.tokens = map[int64]Token{}
	}
	c.tokens[installation] = t
	c.mu.Unlock()
	return t, nil
}

// RepoToken is a token of installation's that reaches repo ("owner/name") and no other repository: the cached
// one while it is fresh, else a new one. A bot works in one repository, so a token that leaks from it reaches
// no further.
func (c *Client) RepoToken(ctx context.Context, installation int64, repo string) (Token, error) {
	c.mu.Lock()
	t := c.repoTokens[repo]
	c.mu.Unlock()
	if t.fresh(c.now()) {
		return t, nil
	}
	_, name, ok := strings.Cut(repo, "/")
	if !ok || name == "" {
		return Token{}, fmt.Errorf("%q isn't an owner/name repository", repo)
	}
	t, err := c.mint(ctx, installation, map[string][]string{"repositories": {name}})
	if err != nil {
		return Token{}, err
	}
	c.mu.Lock()
	if c.repoTokens == nil {
		c.repoTokens = map[string]Token{}
	}
	c.repoTokens[repo] = t
	c.mu.Unlock()
	return t, nil
}

// mint asks GitHub for a new token of installation's, with body narrowing it (nil for none).
func (c *Client) mint(ctx context.Context, installation int64, body any) (Token, error) {
	auth, err := c.jwt()
	if err != nil {
		return Token{}, err
	}
	var out struct {
		Token     string    `json:"token"`
		ExpiresAt time.Time `json:"expires_at"`
	}
	if err := c.do(ctx, http.MethodPost, "/app/installations/"+strconv.FormatInt(installation, 10)+"/access_tokens", auth, body, &out); err != nil {
		return Token{}, err
	}
	if out.Token == "" {
		return Token{}, errors.New("GitHub sent no installation token")
	}
	return Token{Value: out.Token, Expires: out.ExpiresAt}, nil
}

// Bot is the App's bot user, looked up once: the App's slug, then that login's user id.
func (c *Client) Bot(ctx context.Context) (Bot, error) {
	c.mu.Lock()
	b := c.bot
	c.mu.Unlock()
	if b.ID != 0 {
		return b, nil
	}
	auth, err := c.jwt()
	if err != nil {
		return Bot{}, err
	}
	var app struct {
		Slug string `json:"slug"`
	}
	if err := c.do(ctx, http.MethodGet, "/app", auth, nil, &app); err != nil {
		return Bot{}, err
	}
	if app.Slug == "" {
		return Bot{}, errors.New("GitHub sent no App slug")
	}
	var user struct {
		ID int64 `json:"id"`
	}
	if err := c.do(ctx, http.MethodGet, "/users/"+app.Slug+"%5Bbot%5D", "", nil, &user); err != nil {
		return Bot{}, err
	}
	b = Bot{Slug: app.Slug, ID: user.ID}
	c.mu.Lock()
	c.bot = b
	c.mu.Unlock()
	return b, nil
}

func (c *Client) jwt() (string, error) {
	key, err := c.Key()
	if err != nil {
		return "", err
	}
	t, err := JWT(key, c.AppID, c.now())
	if err != nil {
		return "", err
	}
	return "Bearer " + t, nil
}

// do sends one API request with auth, when set, and body as JSON, when not nil, and decodes a 2xx answer into
// out. A 404 is ErrNotInstalled, the one GitHub answers for a repository the App can't see.
func (c *Client) do(ctx context.Context, method, path, auth string, body, out any) error {
	api := c.API
	if api == "" {
		api = DefaultAPI
	}
	var payload io.Reader
	if body != nil {
		b, err := json.Marshal(body)
		if err != nil {
			return err
		}
		payload = bytes.NewReader(b)
	}
	req, err := http.NewRequestWithContext(ctx, method, strings.TrimSuffix(api, "/")+path, payload)
	if err != nil {
		return err
	}
	req.Header.Set("Accept", "application/vnd.github+json")
	req.Header.Set("X-GitHub-Api-Version", "2022-11-28")
	if body != nil {
		req.Header.Set("Content-Type", "application/json")
	}
	if auth != "" {
		req.Header.Set("Authorization", auth)
	}
	h := c.HTTP
	if h == nil {
		h = &http.Client{Timeout: 15 * time.Second}
	}
	res, err := h.Do(req)
	if err != nil {
		return err
	}
	defer res.Body.Close()
	resBody, err := io.ReadAll(io.LimitReader(res.Body, 1<<20))
	if err != nil {
		return err
	}
	switch {
	case res.StatusCode == http.StatusNotFound:
		return ErrNotInstalled
	case res.StatusCode/100 != 2:
		return fmt.Errorf("GitHub answered %s %s with %d: %.200s", method, path, res.StatusCode, resBody)
	}
	return json.Unmarshal(resBody, out)
}
