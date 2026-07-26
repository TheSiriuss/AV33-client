//go:build portable && linux && amd64

package corebundle

import (
	"context"
	"fmt"
	"os"
	"os/exec"

	"golang.org/x/sys/unix"
)

func embeddedCommandContext(
	ctx context.Context,
	arguments ...string,
) (*exec.Cmd, func(), error) {
	if len(embeddedSingBox) == 0 {
		return nil, func() {}, fmt.Errorf("embedded sing-box is empty")
	}
	fd, err := unix.MemfdCreate("av33-sing-box", unix.MFD_CLOEXEC|unix.MFD_ALLOW_SEALING)
	if err != nil {
		return nil, func() {}, err
	}
	file := os.NewFile(uintptr(fd), "av33-sing-box")
	if file == nil {
		_ = unix.Close(fd)
		return nil, func() {}, fmt.Errorf("create sing-box memory file")
	}
	cleanup := func() {
		_ = file.Close()
	}
	if err := writeAll(file, embeddedSingBox); err != nil {
		cleanup()
		return nil, func() {}, err
	}
	if err := unix.Fchmod(fd, 0o700); err != nil {
		cleanup()
		return nil, func() {}, err
	}
	_, _ = unix.FcntlInt(
		uintptr(fd),
		unix.F_ADD_SEALS,
		unix.F_SEAL_SEAL|unix.F_SEAL_SHRINK|unix.F_SEAL_GROW|unix.F_SEAL_WRITE,
	)
	command := exec.CommandContext(ctx, "/proc/self/fd/3", arguments...)
	command.Args[0] = "sing-box"
	command.ExtraFiles = []*os.File{file}
	return command, cleanup, nil
}

func writeAll(file *os.File, data []byte) error {
	for len(data) > 0 {
		written, err := file.Write(data)
		if err != nil {
			return err
		}
		if written == 0 {
			return fmt.Errorf("short write to anonymous executable")
		}
		data = data[written:]
	}
	return nil
}
