//go:build linux

package processutil

import (
	"os"
	"os/exec"
	"syscall"
)

func configureHidden(_ *exec.Cmd) {}

func configureManaged(cmd *exec.Cmd) {
	cmd.SysProcAttr = &syscall.SysProcAttr{
		Setpgid:   true,
		Pdeathsig: syscall.SIGTERM,
	}
}

func manageStarted(_ *exec.Cmd) (*ManagedProcess, error) {
	return nil, nil
}

func terminate(cmd *exec.Cmd) error {
	if cmd == nil || cmd.Process == nil {
		return nil
	}
	if err := syscall.Kill(-cmd.Process.Pid, syscall.SIGTERM); err == nil {
		return nil
	}
	return cmd.Process.Signal(os.Kill)
}
