package processutil

import "os/exec"

type ManagedProcess struct {
	release func() error
}

func (p *ManagedProcess) Release() error {
	if p == nil || p.release == nil {
		return nil
	}
	err := p.release()
	p.release = nil
	return err
}

func ConfigureHidden(cmd *exec.Cmd) {
	configureHidden(cmd)
}

func ConfigureManaged(cmd *exec.Cmd) {
	configureManaged(cmd)
}

func ManageStarted(cmd *exec.Cmd) (*ManagedProcess, error) {
	return manageStarted(cmd)
}

func Terminate(cmd *exec.Cmd) error {
	return terminate(cmd)
}
