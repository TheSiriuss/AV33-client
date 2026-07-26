//go:build !portable || !linux || !amd64

package corebundle

import (
	"context"
	"fmt"
	"os/exec"
)

func embeddedCommandContext(
	context.Context,
	...string,
) (*exec.Cmd, func(), error) {
	return nil, func() {}, fmt.Errorf("in-memory embedded core is unavailable on this platform")
}
