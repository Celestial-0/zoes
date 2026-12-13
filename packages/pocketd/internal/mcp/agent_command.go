package mcp

import (
	"pocketd/internal/orch"
	"time"
)

func (c *Call) dispatch(cmd orch.Command) (orch.Receipt, error) {
	return c.Host.Engine().DispatchAgent(c.Context, c.Caller.ID, cmd)
}
func (c *Call) dispatchWait(cmd orch.Command, wait time.Duration) (orch.Receipt, error) {
	return c.Host.Engine().DispatchAgentWait(c.Context, c.Caller.ID, cmd, wait)
}
