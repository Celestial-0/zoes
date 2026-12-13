package orch

import (
	"context"
	"time"
)

type approvalKey struct{}
type approvals map[string]string

func AgentContext(ctx context.Context) context.Context {
	return context.WithValue(ctx, approvalKey{}, approvals{})
}

// ApproveAgent keeps an approval within the tool call that asked, including its project preparation.
func (e *Engine) ApproveAgent(ctx context.Context, caller string, cmd Command) (Command, error) {
	if e.AuthorizeAgent == nil {
		return cmd, nil
	}
	ceiling, err := e.AuthorizeAgent(ctx, caller, cmd)
	if err != nil {
		return cmd, err
	}
	cmd.AccessCeiling = ceiling
	return cmd, nil
}

func Approved(ctx context.Context, key string) (string, bool) {
	a, _ := ctx.Value(approvalKey{}).(approvals)
	if a == nil {
		return "", false
	}
	v, ok := a[key]
	return v, ok
}
func RememberApproval(ctx context.Context, key, access string) {
	a, _ := ctx.Value(approvalKey{}).(approvals)
	if a == nil {
		return
	}
	a[key] = access
}
func (e *Engine) DispatchAgent(ctx context.Context, caller string, cmd Command) (Receipt, error) {
	cmd, err := e.ApproveAgent(ctx, caller, cmd)
	if err != nil {
		return Receipt{}, err
	}
	return e.Dispatch(cmd)
}
func (e *Engine) DispatchAgentWait(ctx context.Context, caller string, cmd Command, wait time.Duration) (Receipt, error) {
	cmd, err := e.ApproveAgent(ctx, caller, cmd)
	if err != nil {
		return Receipt{}, err
	}
	return e.DispatchWait(cmd, wait)
}
