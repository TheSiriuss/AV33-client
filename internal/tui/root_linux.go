//go:build linux

package tui

import "os"

func isRoot() bool {
	return os.Geteuid() == 0
}
