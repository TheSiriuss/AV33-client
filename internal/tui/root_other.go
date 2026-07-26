//go:build !linux && !freebsd && !netbsd

package tui

func isRoot() bool {
	return false
}
