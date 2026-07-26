package tui

import (
	"encoding/binary"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strings"
)

const (
	portableStateMagic   = "AV33TUISTATEv1!!"
	maxPortableStateSize = 1 << 20
)

type portableSessionState struct {
	Version int     `json:"version"`
	Session session `json:"session"`
}

func portableStateHost() string {
	value := strings.TrimSpace(os.Getenv("AV33_PORTABLE_HOST"))
	if value == "" {
		return ""
	}
	return filepath.Clean(value)
}

func loadPortableSession() (session, bool) {
	host := portableStateHost()
	if host == "." || host == "" {
		return session{}, false
	}
	data, err := os.ReadFile(host)
	if err != nil {
		return session{}, false
	}
	payload, ok := portablePayload(data)
	if !ok {
		return session{}, false
	}
	var state portableSessionState
	if json.Unmarshal(payload, &state) != nil || state.Version != 1 {
		return session{}, false
	}
	return state.Session, true
}

func savePortableSession(stored session) error {
	host := portableStateHost()
	if host == "." || host == "" {
		return errors.New("portable state host is not configured")
	}
	source, err := os.ReadFile(host)
	if err != nil {
		return fmt.Errorf("read portable host: %w", err)
	}
	base, err := stripPortablePayload(source)
	if err != nil {
		return err
	}
	payload, err := json.Marshal(portableSessionState{Version: 1, Session: stored})
	if err != nil {
		return fmt.Errorf("encode portable session: %w", err)
	}
	if len(payload) > maxPortableStateSize {
		return fmt.Errorf("portable session is too large: %d bytes", len(payload))
	}
	output := append(base, payload...)
	var length [4]byte
	binary.LittleEndian.PutUint32(length[:], uint32(len(payload)))
	output = append(output, length[:]...)
	output = append(output, portableStateMagic...)
	if strings.TrimSpace(os.Getenv("AV33_ZERO_FILE_RUNTIME")) == "1" {
		return writePortablePayloadInPlace(host, int64(len(base)), output[len(base):])
	}

	info, err := os.Stat(host)
	if err != nil {
		return fmt.Errorf("stat portable host: %w", err)
	}
	dir := filepath.Dir(host)
	tmp, err := os.CreateTemp(dir, "."+filepath.Base(host)+".state-*")
	if err != nil {
		return fmt.Errorf("create portable state update: %w", err)
	}
	tmpPath := tmp.Name()
	cleanup := func() {
		_ = tmp.Close()
		_ = os.Remove(tmpPath)
	}
	if err := tmp.Chmod(info.Mode().Perm()); err != nil {
		cleanup()
		return fmt.Errorf("preserve portable mode: %w", err)
	}
	if _, err := tmp.Write(output); err != nil {
		cleanup()
		return fmt.Errorf("write portable state update: %w", err)
	}
	if err := tmp.Sync(); err != nil {
		cleanup()
		return fmt.Errorf("sync portable state update: %w", err)
	}
	if err := tmp.Close(); err != nil {
		_ = os.Remove(tmpPath)
		return fmt.Errorf("close portable state update: %w", err)
	}
	if err := os.Rename(tmpPath, host); err != nil {
		_ = os.Remove(tmpPath)
		return fmt.Errorf("replace portable host: %w", err)
	}
	return nil
}

func writePortablePayloadInPlace(host string, offset int64, payload []byte) error {
	file, err := os.OpenFile(host, os.O_WRONLY, 0)
	if err != nil {
		return fmt.Errorf("open portable host for state update: %w", err)
	}
	defer file.Close()
	written, err := file.WriteAt(payload, offset)
	if err != nil {
		return fmt.Errorf("write portable state: %w", err)
	}
	if written != len(payload) {
		return fmt.Errorf("write portable state: short write %d of %d bytes", written, len(payload))
	}
	if err := file.Truncate(offset + int64(len(payload))); err != nil {
		return fmt.Errorf("truncate portable state: %w", err)
	}
	if err := file.Sync(); err != nil {
		return fmt.Errorf("sync portable state: %w", err)
	}
	return nil
}

// EmbeddedKey returns the key stored in the current single-file launcher.
func EmbeddedKey() string {
	stored, ok := loadPortableSession()
	if !ok {
		return ""
	}
	return strings.TrimSpace(stored.Key)
}

// SaveEmbeddedKey updates only the key in the current single-file launcher.
func SaveEmbeddedKey(key string) error {
	stored, _ := loadPortableSession()
	stored.Key = strings.TrimSpace(key)
	return savePortableSession(stored)
}

func portablePayload(data []byte) ([]byte, bool) {
	magic := []byte(portableStateMagic)
	if len(data) < len(magic)+4 || string(data[len(data)-len(magic):]) != portableStateMagic {
		return nil, false
	}
	lengthOffset := len(data) - len(magic) - 4
	length := int(binary.LittleEndian.Uint32(data[lengthOffset : lengthOffset+4]))
	if length <= 0 || length > maxPortableStateSize || length > lengthOffset {
		return nil, false
	}
	payload := data[lengthOffset-length : lengthOffset]
	return payload, true
}

func stripPortablePayload(data []byte) ([]byte, error) {
	payload, ok := portablePayload(data)
	if !ok {
		return append([]byte(nil), data...), nil
	}
	baseLength := len(data) - len(portableStateMagic) - 4 - len(payload)
	if baseLength < 4 {
		return nil, errors.New("portable state footer is invalid")
	}
	return append([]byte(nil), data[:baseLength]...), nil
}
