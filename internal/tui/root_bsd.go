//go:build freebsd || netbsd

package tui

import "os"

func isRoot() bool {
	return os.Geteuid() == 0
}
