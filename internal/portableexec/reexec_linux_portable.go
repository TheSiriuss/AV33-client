//go:build portable && linux

package portableexec

import (
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"strings"

	"golang.org/x/sys/unix"
)

const (
	reexecEnvironment = "AV33_MEMFD_EXEC"
	hostEnvironment   = "AV33_PORTABLE_HOST"
	zeroFileRuntime   = "AV33_ZERO_FILE_RUNTIME"
)

// Prepare re-executes the installed portable ELF from an anonymous memfd.
// The installed inode is then free to hold mutable state in its own footer.
func Prepare(requireRoot bool) error {
	if os.Getenv(reexecEnvironment) == "1" {
		return nil
	}
	host, err := os.Executable()
	if err != nil {
		return fmt.Errorf("resolve portable executable: %w", err)
	}
	host, err = filepath.Abs(host)
	if err != nil {
		return fmt.Errorf("resolve portable executable path: %w", err)
	}
	if resolved, resolveErr := filepath.EvalSymlinks(host); resolveErr == nil {
		host = resolved
	}
	if requireRoot && os.Geteuid() != 0 {
		sudo, lookErr := exec.LookPath("sudo")
		if lookErr != nil {
			return fmt.Errorf("AV33 needs root for the Linux TUN interface: %w", lookErr)
		}
		arguments := append([]string{"sudo", "--", host}, os.Args[1:]...)
		return unix.Exec(sudo, arguments, os.Environ())
	}

	source, err := os.Open(host)
	if err != nil {
		return fmt.Errorf("open portable executable: %w", err)
	}
	defer source.Close()

	fd, err := unix.MemfdCreate("av33-runtime", unix.MFD_ALLOW_SEALING)
	if err != nil {
		return fmt.Errorf("create anonymous runtime: %w", err)
	}
	runtimeFile := os.NewFile(uintptr(fd), "av33-runtime")
	if runtimeFile == nil {
		_ = unix.Close(fd)
		return fmt.Errorf("create anonymous runtime file")
	}
	defer runtimeFile.Close()
	if _, err := io.Copy(runtimeFile, source); err != nil {
		return fmt.Errorf("load portable executable into memory: %w", err)
	}
	if err := unix.Fchmod(fd, 0o700); err != nil {
		return fmt.Errorf("make anonymous runtime executable: %w", err)
	}
	_, _ = unix.FcntlInt(
		uintptr(fd),
		unix.F_ADD_SEALS,
		unix.F_SEAL_SEAL|unix.F_SEAL_SHRINK|unix.F_SEAL_GROW|unix.F_SEAL_WRITE,
	)

	environment := replaceEnvironment(os.Environ(), hostEnvironment, host)
	environment = replaceEnvironment(environment, reexecEnvironment, "1")
	environment = replaceEnvironment(environment, zeroFileRuntime, "1")
	runtimePath := fmt.Sprintf("/proc/self/fd/%d", fd)
	if err := unix.Exec(runtimePath, os.Args, environment); err != nil {
		return fmt.Errorf("execute anonymous runtime: %w", err)
	}
	return nil
}

func replaceEnvironment(environment []string, key, value string) []string {
	prefix := key + "="
	result := make([]string, 0, len(environment)+1)
	for _, entry := range environment {
		if !strings.HasPrefix(entry, prefix) {
			result = append(result, entry)
		}
	}
	return append(result, prefix+value)
}
