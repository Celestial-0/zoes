package wsserver

import (
	"errors"
	"fmt"
	"log"
	"slices"

	"pocketd/internal/botstore"
	"pocketd/internal/proto"
)

// connectorVerb serves bot.connector.set and bot.connector.delete to a connection that offers bots.v2, answered as
// every bot verb is (botDone); the bots.v2 feed sends the changed bot.list.
func (c *conn) connectorVerb(m proto.ClientMessage) error {
	if c.s.Bots == nil || !slices.Contains(c.caps, proto.CapBotsV2) {
		return proto.ErrMalformed
	}
	switch m.Type {
	case "bot.connector.set":
		c.botDone(m.ID, c.s.setConnector(m.BotID, botstore.Connector{Name: m.Name, Config: m.Config}, m.Secrets))
	case "bot.connector.delete":
		c.botDone(m.ID, c.s.deleteConnector(m.BotID, m.Name))
	default:
		return proto.ErrMalformed
	}
	return nil
}

// setConnector saves c for botID and its secrets in the secret store. A key c names that secrets leaves out keeps
// its stored value; a key the connector's old config named and c does not is deleted.
func (s *Server) setConnector(botID string, c botstore.Connector, secrets map[string]string) error {
	if err := botstore.CheckConnector(c); err != nil {
		return err
	}
	named := botstore.SecretKeys(c.Config)
	for key := range secrets {
		if !slices.Contains(named, key) {
			return fmt.Errorf("%s: the secret %s is named by no {{secret:%s}} in its env or headers", c.Name, key, key)
		}
	}
	if len(secrets) > 0 && s.Secrets == nil {
		return errors.New("this computer's pocketd has no secret store")
	}
	old, err := s.connector(botID, c.Name)
	if err != nil && !errors.Is(err, errNoConnector) {
		return err
	}
	if err := s.Bots.SetConnector(botID, c); err != nil {
		return err
	}
	for key, value := range secrets {
		if err := s.Secrets.Set(botstore.SecretItem(botID, c.Name, key), value); err != nil {
			return fmt.Errorf("%s: saving the secret %s: %w", c.Name, key, err)
		}
	}
	for _, key := range botstore.SecretKeys(old.Config) {
		if !slices.Contains(named, key) {
			s.forgetSecret(botID, c.Name, key)
		}
	}
	return nil
}

// deleteConnector removes botID's connector name and its secrets.
func (s *Server) deleteConnector(botID, name string) error {
	c, err := s.connector(botID, name)
	if err != nil {
		return err
	}
	if err := s.Bots.DeleteConnector(botID, name); err != nil {
		return err
	}
	for _, key := range botstore.SecretKeys(c.Config) {
		s.forgetSecret(botID, name, key)
	}
	return nil
}

// forgetConnectorSecrets deletes every secret connectors cs of botID name; bot.delete calls it once DeleteBot has
// succeeded, with the connectors it read before, since the rows cascade with the bot and the secret store does not.
func (s *Server) forgetConnectorSecrets(botID string, cs []botstore.Connector) {
	for _, c := range cs {
		for _, key := range botstore.SecretKeys(c.Config) {
			s.forgetSecret(botID, c.Name, key)
		}
	}
}

var errNoConnector = errors.New("no such connector")

// connector is botID's connector name: ErrUnknown for a missing bot, errNoConnector (with the name) for a missing
// connector, so botDone keeps unknown_bot for the bot alone.
func (s *Server) connector(botID, name string) (botstore.Connector, error) {
	if _, err := s.Bots.Bot(botID); err != nil {
		return botstore.Connector{}, err
	}
	cs, err := s.Bots.Connectors(botID)
	if err != nil {
		return botstore.Connector{}, err
	}
	if i := slices.IndexFunc(cs, func(c botstore.Connector) bool { return c.Name == name }); i >= 0 {
		return cs[i], nil
	}
	return botstore.Connector{}, fmt.Errorf("this bot has no connector named %s: %w", name, errNoConnector)
}

// forgetSecret deletes one secret; a failure is logged by item name, never with a value: once the row is gone nothing
// reads it.
func (s *Server) forgetSecret(botID, connector, key string) {
	if s.Secrets == nil {
		return
	}
	item := botstore.SecretItem(botID, connector, key)
	if err := s.Secrets.Delete(item); err != nil {
		log.Printf("connectors: deleting %s: %v", item, err)
	}
}
