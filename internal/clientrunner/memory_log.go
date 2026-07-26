package clientrunner

import (
	"bytes"
	"os"
	"strings"
	"sync"
)

const memoryLogLimit = 256 << 10

type memoryLog struct {
	mu   sync.Mutex
	data []byte
}

func (log *memoryLog) Write(data []byte) (int, error) {
	log.mu.Lock()
	defer log.mu.Unlock()
	size := len(data)
	log.data = append(log.data, data...)
	if len(log.data) > memoryLogLimit {
		start := len(log.data) - memoryLogLimit
		if newline := bytes.IndexByte(log.data[start:], '\n'); newline >= 0 {
			start += newline + 1
		}
		log.data = append(log.data[:0], log.data[start:]...)
	}
	return size, nil
}

func (log *memoryLog) Lines(maxLines int) []string {
	if log == nil {
		return nil
	}
	log.mu.Lock()
	snapshot := string(append([]byte(nil), log.data...))
	log.mu.Unlock()
	raw := strings.Split(strings.TrimSpace(snapshot), "\n")
	if len(raw) == 1 && raw[0] == "" {
		return nil
	}
	if maxLines > 0 && len(raw) > maxLines {
		raw = raw[len(raw)-maxLines:]
	}
	return raw
}

func zeroFileRuntimeEnabled() bool {
	return strings.TrimSpace(os.Getenv("AV33_ZERO_FILE_RUNTIME")) == "1"
}
