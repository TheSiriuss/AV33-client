//go:build !portable || !linux

package portableexec

func Prepare(bool) error {
	return nil
}
