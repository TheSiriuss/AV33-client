package corebundle

import (
	"context"
	"fmt"
	"os/exec"
)

// CommandContext creates a core process. In-memory portable cores are exposed
// only to the child through an inherited anonymous file descriptor.
func CommandContext(
	ctx context.Context,
	resolved ResolveResult,
	arguments ...string,
) (*exec.Cmd, func(), error) {
	if !resolved.InMemory {
		return exec.CommandContext(ctx, resolved.Path, arguments...), func() {}, nil
	}
	command, cleanup, err := embeddedCommandContext(ctx, arguments...)
	if err != nil {
		return nil, func() {}, fmt.Errorf("prepare in-memory core: %w", err)
	}
	return command, cleanup, nil
}
