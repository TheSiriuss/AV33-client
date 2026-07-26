//go:build linux

package processutil

import (
	"errors"
	"os"
	"os/exec"
	"strconv"
	"strings"
	"syscall"
	"testing"
	"time"
)

func TestManagedChildDiesWithItsParent(t *testing.T) {
	pidFile := os.Getenv("AV33_PDEATH_FILE")
	if pidFile == "" {
		pidFile = t.TempDir() + "/child.pid"
	}
	if os.Getenv("AV33_PDEATH_HELPER") == "1" {
		child := exec.Command("sleep", "30")
		ConfigureManaged(child)
		if err := child.Start(); err != nil {
			os.Exit(2)
		}
		if err := os.WriteFile(pidFile, []byte(strconv.Itoa(child.Process.Pid)), 0o600); err != nil {
			os.Exit(3)
		}
		select {}
	}

	parent := exec.Command(os.Args[0], "-test.run=^TestManagedChildDiesWithItsParent$")
	parent.Env = append(os.Environ(), "AV33_PDEATH_HELPER=1")
	parent.Env = append(parent.Env, "AV33_PDEATH_FILE="+pidFile)
	if err := parent.Start(); err != nil {
		t.Fatal(err)
	}
	defer func() { _ = parent.Process.Kill() }()

	var childPID int
	deadline := time.Now().Add(5 * time.Second)
	for time.Now().Before(deadline) {
		data, err := os.ReadFile(pidFile)
		if err == nil {
			childPID, _ = strconv.Atoi(strings.TrimSpace(string(data)))
			if childPID > 0 {
				break
			}
		}
		time.Sleep(25 * time.Millisecond)
	}
	if childPID == 0 {
		t.Fatal("managed child pid was not reported")
	}
	if err := parent.Process.Kill(); err != nil {
		t.Fatal(err)
	}
	_ = parent.Wait()

	deadline = time.Now().Add(5 * time.Second)
	for time.Now().Before(deadline) {
		if processGoneOrZombie(childPID) {
			return
		}
		time.Sleep(25 * time.Millisecond)
	}
	_ = syscall.Kill(childPID, syscall.SIGKILL)
	t.Fatalf("managed child %d survived parent death", childPID)
}

func processGoneOrZombie(pid int) bool {
	err := syscall.Kill(pid, 0)
	if errors.Is(err, syscall.ESRCH) {
		return true
	}
	data, err := os.ReadFile("/proc/" + strconv.Itoa(pid) + "/stat")
	if err != nil {
		return os.IsNotExist(err)
	}
	fields := strings.Fields(string(data))
	return len(fields) > 2 && fields[2] == "Z"
}
